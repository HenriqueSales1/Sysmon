use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::collector::{ProcInfo, Snapshot};
use crate::gpu::AdapterId;

 pub const HISTORY: usize = 60;

 pub static WANT_PROCESSES: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct History {
    pub cpu: VecDeque<f32>,
    pub ram: VecDeque<f32>,
    pub gpu: HashMap<AdapterId, VecDeque<f32>>,
    pub disk_read: VecDeque<f32>,
    pub disk_write: VecDeque<f32>,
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
        self.gpu.retain(|id, _| s.gpus.iter().any(|gpu| gpu.id == *id));
        for gpu in &s.gpus {
            if let Some(usage) = gpu.usage {
                push(self.gpu.entry(gpu.id).or_default(), usage);
            }
        }
        push(&mut self.disk_read, s.disk_read_mbs);
        push(&mut self.disk_write, s.disk_write_mbs);
    }
}

#[derive(Default)]
pub struct Shared {
    pub latest: Snapshot,
    pub hist: History,
    pub processes: Vec<ProcInfo>,
}

pub type SharedState = Arc<Mutex<Shared>>;