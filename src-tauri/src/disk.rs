use std::collections::BTreeMap;

use windows_sys::Win32::System::Performance::PDH_HCOUNTER;

use crate::pdh::{self, Query};

const MIB: f64 = 1024.0 * 1024.0;

#[derive(Clone, Debug)]
pub struct DiskActivity {
    pub number: u32,
    pub label: String,
    pub rates: Option<(f32, f32)>,
}

pub struct DiskMonitor {
    query: Query,
    read: PDH_HCOUNTER,
    write: PDH_HCOUNTER,
    last: Vec<DiskActivity>,
}

impl DiskMonitor {
    pub fn new() -> Option<Self> {
        let query = Query::new()?;
        let read = query.add(r"\PhysicalDisk(*)\Disk Read Bytes/sec");
        let write = query.add(r"\PhysicalDisk(*)\Disk Write Bytes/sec");
        query.collect();
        Some(Self {
            query,
            read,
            write,
            last: Vec::new(),
        })
    }

    pub fn sample(&mut self) -> Vec<DiskActivity> {
        if self.query.collect() {
            let mut reads = BTreeMap::new();
            let mut writes = BTreeMap::new();
            let read_ok = pdh::visit(self.read, |name, value| {
                if let Some((number, label)) = disk_instance(name) {
                    reads.insert(number, (label, value));
                }
            });
            let write_ok = pdh::visit(self.write, |name, value| {
                if let Some((number, _)) = disk_instance(name) {
                    writes.insert(number, value);
                }
            });
            if read_ok && write_ok {
                self.last = reads
                    .into_iter()
                    .map(|(number, (label, read))| {
                        let rates = read
                            .zip(writes.get(&number).copied().flatten())
                            .map(|(read, write)| ((read / MIB) as f32, (write / MIB) as f32));
                        DiskActivity {
                            number,
                            label,
                            rates,
                        }
                    })
                    .collect();
                return self.last.clone();
            }
        }
        for disk in &mut self.last {
            disk.rates = None;
        }
        self.last.clone()
    }
}

fn disk_instance(name: &str) -> Option<(u32, String)> {
    let mut parts = name.splitn(2, ' ');
    let number = parts.next()?.parse().ok()?;
    let volumes = parts.next().unwrap_or_default().trim();
    let label = if volumes.is_empty() {
        format!("Disco {number}")
    } else {
        format!("Disco {number} ({volumes})")
    };
    Some((number, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_one_instance_for_a_physical_disk_with_multiple_partitions() {
        assert_eq!(
            disk_instance("12 C: D:"),
            Some((12, "Disco 12 (C: D:)".into()))
        );
        assert_eq!(disk_instance("3"), Some((3, "Disco 3".into())));
        assert_eq!(disk_instance("_Total"), None);
    }

    #[test]
    #[ignore = "depende dos contadores e do hardware do Windows"]
    fn reads_real_physical_disks() {
        let mut monitor = DiskMonitor::new().unwrap();
        let mut disks = Vec::new();
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            disks = monitor.sample();
            if disks.iter().filter(|disk| disk.rates.is_some()).count() >= 2 {
                break;
            }
        }
        assert!(
            !disks.is_empty(),
            "o Windows não forneceu instâncias PhysicalDisk"
        );
        assert!(disks.iter().any(|disk| disk.rates.is_some()));
        eprintln!("{disks:?}");
    }
}
