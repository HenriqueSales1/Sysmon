use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::collector::{ProcInfo, Snapshot};
use crate::gpu::AdapterId;

pub const HISTORY: usize = 60;

pub static WANT_PROCESSES: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Default)]
pub struct DiskHistory {
    pub read: VecDeque<f32>,
    pub write: VecDeque<f32>,
}

#[derive(Clone, Default)]
pub struct History {
    pub cpu: VecDeque<f32>,
    pub ram: VecDeque<f32>,
    pub gpu: HashMap<AdapterId, VecDeque<f32>>,
    pub disk_read: VecDeque<f32>,
    pub disk_write: VecDeque<f32>,
    pub physical_disks: HashMap<u32, DiskHistory>,
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY {
        q.pop_front();
    }
    q.push_back(v);
}

impl History {
    pub fn push_snapshot(&mut self, s: &Snapshot) {
        push(&mut self.cpu, s.cpu);
        push(&mut self.ram, s.ram_pct);
        self.gpu
            .retain(|id, _| s.gpus.iter().any(|gpu| gpu.id == *id));
        for gpu in &s.gpus {
            if let Some(usage) = gpu.usage {
                push(self.gpu.entry(gpu.id).or_default(), usage);
            }
        }
        push(&mut self.disk_read, s.disk_read_mbs);
        push(&mut self.disk_write, s.disk_write_mbs);
        self.physical_disks.retain(|number, _| {
            s.physical_disks
                .iter()
                .any(|disk| disk.number == *number && disk.rates.is_some())
        });
        for disk in &s.physical_disks {
            if let Some((read, write)) = disk.rates {
                let series = self.physical_disks.entry(disk.number).or_default();
                push(&mut series.read, read);
                push(&mut series.write, write);
            }
        }
    }
}

#[derive(Default)]
pub struct Shared {
    pub latest: Snapshot,
    pub hist: History,
    pub processes: Vec<ProcInfo>,
}

pub type SharedState = Arc<Mutex<Shared>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::DiskActivity;

    #[test]
    fn retains_separate_bounded_histories_and_discards_disconnected_disks() {
        let mut history = History::default();
        let disk = |number, rates| DiskActivity {
            number,
            label: String::new(),
            rates,
        };
        let mut snapshot = Snapshot {
            physical_disks: vec![disk(0, Some((2.0, 3.0))), disk(1, Some((8.0, 9.0)))],
            ..Default::default()
        };
        for _ in 0..HISTORY + 1 {
            history.push_snapshot(&snapshot);
        }
        assert_eq!(
            history.physical_disks[&0].read,
            VecDeque::from(vec![2.0; HISTORY])
        );
        assert_eq!(
            history.physical_disks[&1].write,
            VecDeque::from(vec![9.0; HISTORY])
        );
        snapshot.physical_disks.remove(0);
        history.push_snapshot(&snapshot);
        assert!(!history.physical_disks.contains_key(&0));
        snapshot.physical_disks[0].rates = None;
        history.push_snapshot(&snapshot);
        assert!(history.physical_disks.is_empty());
    }
}
