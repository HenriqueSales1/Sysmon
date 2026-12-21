use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use sysinfo::{DiskRefreshKind, Disks, ProcessesToUpdate, System};

use crate::disk::{DiskActivity, DiskMonitor};
use crate::gpu::{GpuInfo, GpuMonitor};
use crate::shared::{SharedState, WANT_PROCESSES};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MIB: f32 = 1024.0 * 1024.0;

#[derive(Clone, Debug, Default)]
pub struct DiskInfo {
    pub name: String,
    pub used_pct: f32,
    pub used_gb: f64,
    pub total_gb: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ProcInfo {
    pub name: String,
    pub cpu: f32,
    pub mem_mb: f64,
    pub count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub cpu_name: String,
    pub cpu_freq_mhz: u64,
    pub cpu_physical: usize,
    pub cpu_logical: usize,
    pub gpus: Vec<GpuInfo>,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_pct: f32,
    pub disks: Vec<DiskInfo>,
    pub physical_disks: Vec<DiskActivity>,
    pub disk_read_mbs: f32,
    pub disk_write_mbs: f32,
    pub uptime_s: u64,
}

fn disk_label(mount: &Path) -> String {
    let raw = mount.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\\', '/']);
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        trimmed[..1].to_string()
    } else if trimmed.is_empty() {
        raw.into_owned()
    } else {
        trimmed.to_string()
    }
}

pub fn spawn<F>(shared: SharedState, interval: Duration, per_disk: bool, on_tick: F)
where
    F: Fn(&Snapshot) + Send + 'static,
{
    thread::spawn(move || {
        let mut sys = System::new();
        let mut gpu_monitor = GpuMonitor::new();
        let mut disk_monitor = if per_disk { DiskMonitor::new() } else { None };

        let disk_kind = DiskRefreshKind::nothing().with_storage().with_io_usage();
        let mut disks = Disks::new_with_refreshed_list_specifics(disk_kind);

        sys.refresh_cpu_all();
        let cpu_name = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default();
        let cpu_physical = sys.physical_core_count().unwrap_or(0);

        let mut last = Instant::now();
        let mut wait = Duration::from_millis(700);

        loop {
            thread::sleep(wait);
            wait = interval;
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32().max(0.2);
            last = now;

            sys.refresh_cpu_all();
            sys.refresh_memory();
            disks.refresh_specifics(true, disk_kind);

            let mut procs: Option<Vec<ProcInfo>> = None;
            if WANT_PROCESSES.load(Ordering::Relaxed) {
                sys.refresh_processes(ProcessesToUpdate::All, true);
                let ncpu = sys.cpus().len().max(1) as f32;
                let mut map: HashMap<String, (f32, u64, usize)> = HashMap::new();
                for p in sys.processes().values() {
                    let e = map
                        .entry(p.name().to_string_lossy().into_owned())
                        .or_insert((0.0, 0, 0));
                    e.0 += p.cpu_usage() / ncpu;
                    e.1 += p.memory();
                    e.2 += 1;
                }
                procs = Some(
                    map.into_iter()
                        .map(|(name, (cpu, mem, count))| ProcInfo {
                            name,
                            cpu,
                            mem_mb: mem as f64 / (1024.0 * 1024.0),
                            count,
                        })
                        .collect(),
                );
            }

            let (mut read, mut written) = (0u64, 0u64);
            let mut disk_list: Vec<DiskInfo> = Vec::new();
            for d in disks
                .iter()
                .filter(|d| !d.is_removable() && d.total_space() > 0)
            {
                let u = d.usage();
                read += u.read_bytes;
                written += u.written_bytes;
                let total = d.total_space() as f64;
                let used = total - d.available_space() as f64;
                disk_list.push(DiskInfo {
                    name: disk_label(d.mount_point()),
                    used_pct: (used / total * 100.0) as f32,
                    used_gb: used / GIB,
                    total_gb: total / GIB,
                });
            }
            disk_list.sort_by(|a, b| a.name.cmp(&b.name));

            let ram_total = sys.total_memory() as f64;
            let ram_used = sys.used_memory() as f64;
            let gpus = gpu_monitor.sample(now);

            let snap = Snapshot {
                cpu: sys.global_cpu_usage(),
                cores: sys.cpus().iter().map(|c| c.cpu_usage()).collect(),
                cpu_name: cpu_name.clone(),
                cpu_freq_mhz: sys.cpus().first().map(|c| c.frequency()).unwrap_or(0),
                cpu_physical,
                cpu_logical: sys.cpus().len(),
                gpus,
                ram_used_gb: ram_used / GIB,
                ram_total_gb: ram_total / GIB,
                ram_pct: if ram_total > 0.0 {
                    (ram_used / ram_total * 100.0) as f32
                } else {
                    0.0
                },
                disks: disk_list,
                physical_disks: disk_monitor
                    .as_mut()
                    .map_or_else(Vec::new, DiskMonitor::sample),
                disk_read_mbs: read as f32 / dt / MIB,
                disk_write_mbs: written as f32 / dt / MIB,
                uptime_s: System::uptime(),
            };

            {
                let mut g = shared.lock().unwrap_or_else(|e| e.into_inner());
                g.latest = snap.clone();
                g.hist.push_snapshot(&snap);
                if let Some(p) = procs {
                    g.processes = p;
                }
            }

            on_tick(&snap);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_disk_labels() {
        assert_eq!(disk_label(Path::new(r"C:\")), "C");
        assert_eq!(disk_label(Path::new("D:/")), "D");
        assert_eq!(disk_label(Path::new(r"C:\mnt\dados\")), r"C:\mnt\dados");
    }
}
