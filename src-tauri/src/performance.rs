use crate::shared::{Shared, SharedState};
use serde::Serialize;
use std::collections::VecDeque;

#[derive(Serialize)]
pub struct Performance {
    cpu: Cpu,
    memory: Memory,
    gpus: Vec<Gpu>,
    disks: Vec<Disk>,
    volumes: Vec<Volume>,
}

#[derive(Serialize)]
struct Cpu {
    model: String,
    physical: usize,
    cores: Vec<f32>,
    mhz: u64,
    uptime: u64,
    history: VecDeque<f32>,
}

#[derive(Serialize)]
struct Memory {
    used: f64,
    total: f64,
    history: VecDeque<f32>,
}

#[derive(Serialize)]
struct Gpu {
    id: String,
    name: String,
    temperature: Option<u32>,
    dedicated_used: Option<f64>,
    dedicated_total: f64,
    shared_used: Option<f64>,
    shared_total: f64,
    history: Option<VecDeque<f32>>,
}

#[derive(Serialize)]
struct Disk {
    id: String,
    label: String,
    volumes: Vec<String>,
    read: VecDeque<f32>,
    write: VecDeque<f32>,
}

#[derive(Serialize)]
struct Volume {
    name: String,
    used: f64,
    total: f64,
    percent: f32,
}

impl From<&Shared> for Performance {
    fn from(data: &Shared) -> Self {
        let s = &data.latest;
        let h = &data.hist;
        let mut disks = vec![Disk {
            id: "all".into(),
            label: "Todos os discos".into(),
            volumes: Vec::new(),
            read: h.disk_read.clone(),
            write: h.disk_write.clone(),
        }];
        for disk in &s.physical_disks {
            let history = h.physical_disks.get(&disk.number);
            disks.push(Disk {
                id: disk.number.to_string(),
                label: disk.label.clone(),
                volumes: disk
                    .label
                    .split_whitespace()
                    .filter_map(|part| part.trim_matches(['(', ')']).strip_suffix(':'))
                    .map(str::to_owned)
                    .collect(),
                read: history.map(|v| v.read.clone()).unwrap_or_default(),
                write: history.map(|v| v.write.clone()).unwrap_or_default(),
            });
        }
        Self {
            cpu: Cpu {
                model: s.cpu_name.clone(),
                physical: s.cpu_physical,
                cores: s.cores.clone(),
                mhz: s.cpu_freq_mhz,
                uptime: s.uptime_s,
                history: h.cpu.clone(),
            },
            memory: Memory {
                used: s.ram_used_gb,
                total: s.ram_total_gb,
                history: h.ram.clone(),
            },
            gpus: s
                .gpus
                .iter()
                .map(|gpu| Gpu {
                    id: gpu.id.to_string(),
                    name: gpu.name.clone(),
                    temperature: gpu.temperature,
                    dedicated_used: gpu.dedicated_used,
                    dedicated_total: gpu.dedicated_total,
                    shared_used: gpu.shared_used,
                    shared_total: gpu.shared_total,
                    history: gpu.usage.and_then(|_| h.gpu.get(&gpu.id).cloned()),
                })
                .collect(),
            disks,
            volumes: s
                .disks
                .iter()
                .map(|v| Volume {
                    name: v.name.clone(),
                    used: v.used_gb,
                    total: v.total_gb,
                    percent: v.used_pct,
                })
                .collect(),
        }
    }
}

#[tauri::command]
pub fn performance_snapshot(state: tauri::State<'_, SharedState>) -> Option<Performance> {
    let data = state.lock().unwrap_or_else(|e| e.into_inner());
    (!data.hist.cpu.is_empty()).then(|| Performance::from(&*data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{disk::DiskActivity, gpu::GpuInfo, shared::HISTORY};

    #[test]
    fn paired_series_follow_hardware_and_do_not_reuse_unavailable_readings() {
        let mut data = Shared::default();
        data.latest.gpus.push(GpuInfo {
            usage: Some(0.0),
            ..Default::default()
        });
        data.latest.physical_disks = [2, 7]
            .map(|number| DiskActivity {
                number,
                label: format!("Disco {number} (C: D:)"),
                rates: Some((number as f32, 0.0)),
            })
            .to_vec();
        for i in 0..=HISTORY {
            data.latest.cpu = i as f32;
            data.latest.ram_pct = 42.0;
            data.latest.disk_read_mbs = 9.0;
            data.hist.push_snapshot(&data.latest);
        }
        data.latest.physical_disks.reverse();
        let view = Performance::from(&data);
        assert_eq!(view.cpu.history.len(), HISTORY);
        assert_eq!(view.cpu.history[0], 1.0);
        assert_eq!(view.memory.history, data.hist.ram);
        assert_eq!(view.gpus[0].history.as_ref().unwrap()[0], 0.0);
        assert_eq!(view.disks[0].read, data.hist.disk_read);
        assert_eq!(view.disks[1].id, "7");
        assert_eq!(view.disks[1].read[0], 7.0);
        assert_eq!(view.disks[1].volumes, ["C", "D"]);
        assert_eq!(view.disks[2].read[0], 2.0);
        data.latest.gpus[0].usage = None;
        data.latest.physical_disks[0].rates = None;
        data.latest.physical_disks.pop();
        data.hist.push_snapshot(&data.latest);
        let view = Performance::from(&data);
        assert!(view.gpus[0].history.is_none());
        assert_eq!(view.disks.len(), 2);
        assert!(view.disks[1].read.is_empty());
        assert!(view.disks[1].write.is_empty());
    }
}
