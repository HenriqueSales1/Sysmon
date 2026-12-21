use super::{
    catalog, channel, files::Inventory, walk::Stats, Category, Kind, Outcome, Plan, Session,
};
use std::{
    fs::File,
    io::{self, Write},
    time::Instant,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramData, FOLDERID_Windows};

const IDS: [&str; 3] = ["temp_windows", "winupdate", "wer_system"];
const LOST: &str =
    "Permissão expirada ou auxiliar indisponível. Inclua as categorias do sistema novamente.";

pub(super) struct Access {
    pipe: File,
    started: Instant,
}

pub fn worker(pid: u32) -> io::Result<()> {
    if !crate::sysutil::is_elevated() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let pipe = channel::connect(pid)?;
    let windows = crate::sysutil::known_folder(&FOLDERID_Windows)?;
    let program_data = crate::sysutil::known_folder(&FOLDERID_ProgramData)?;
    serve(
        pipe,
        catalog::system_categories(Some(windows), Some(program_data)),
    )
}

pub(super) fn serve(mut pipe: File, categories: [Category; 3]) -> io::Result<()> {
    let mut inventories = Vec::new();
    for (cat, id) in categories.iter().zip(IDS) {
        if !cat.needs_admin || cat.id != id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let Kind::Folders(targets) = &cat.kind else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let (inventory, stats) = Inventory::measure(targets);
        channel::send(&mut pipe, &stats)?;
        inventories.push((inventory, targets));
    }
    let mask = channel::selection(&mut pipe, channel::TTL)?;
    for (i, (inventory, targets)) in inventories.into_iter().enumerate() {
        if mask & (1 << i) != 0 {
            let result = inventory.remove(targets);
            channel::send(&mut pipe, &result)?;
        }
    }
    Ok(())
}

impl Access {
    #[cfg(test)]
    pub(super) fn expire_for_test(&mut self) {
        self.started -= channel::TTL;
    }
    pub(super) fn open(mut pipe: File) -> Result<(Self, [Stats; 3]), &'static str> {
        let mut stats = <[Stats; 3]>::default();
        for stat in &mut stats {
            *stat = channel::receive(&mut pipe)
                .map_err(|_| "Não foi possível medir as categorias do sistema.")?;
        }
        Ok((
            Self {
                pipe,
                started: Instant::now(),
            },
            stats,
        ))
    }

    pub(super) fn ms_left(&self) -> u64 {
        channel::TTL
            .saturating_sub(self.started.elapsed())
            .as_millis() as u64
    }

    pub(super) fn apply(mut access: Option<Self>, plans: &[Plan]) -> Vec<Outcome> {
        let selected: Vec<_> = IDS
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                plans
                    .iter()
                    .find(|p| p.remote && p.row.id == *id)
                    .map(|p| (index, p))
            })
            .collect();
        if selected.is_empty() {
            return vec![];
        }
        let mask = selected
            .iter()
            .fold(0u8, |mask, (index, _)| mask | (1 << index));
        let mut connected = access
            .as_mut()
            .filter(|a| a.ms_left() > 0)
            .and_then(|a| a.pipe.write_all(&[mask]).ok().map(|_| a));
        let mut results = Vec::new();
        for (_, p) in selected {
            let stats = connected
                .as_mut()
                .and_then(|a| channel::receive(&mut a.pipe).ok());
            if stats.is_none() {
                connected = None;
            }
            results.push(p.outcome(stats.ok_or(LOST)));
        }
        results
    }
}

impl Session {
    pub(super) fn install(&mut self, result: Result<(Access, [Stats; 3]), &'static str>) {
        self.view.running = false;
        self.view.authorizing = false;
        match result {
            Ok((access, stats)) => {
                self.view.notice = None;
                self.view.revision += 1;
                self.view.system_ms = access.ms_left();
                self.access = Some(access);
                for (id, stats) in IDS.into_iter().zip(stats) {
                    if let Some(plan) = self
                        .plans
                        .iter_mut()
                        .find(|p| p.category.needs_admin && p.row.id == id)
                    {
                        plan.remote = true;
                        plan.row.locked = false;
                        plan.row.set_stats(stats, false);
                        plan.row.note = plan.row.note.or(Some("Sistema"));
                    }
                }
                self.view.rows = self.plans.iter().map(|p| p.row.clone()).collect();
            }
            Err(reason) => self.view.notice = Some(reason),
        }
    }

    pub(super) fn expire(&mut self) {
        let Some(access) = self.access.as_ref() else {
            return;
        };
        self.view.system_ms = access.ms_left();
        if self.view.system_ms == 0 {
            self.access = None;
            self.view.revision += 1;
            self.view.notice = Some(LOST);
            for p in self.plans.iter_mut().filter(|p| p.remote) {
                p.remote = false;
                p.row.locked = true;
                p.row.note = Some("Requer administrador");
                p.row.bytes = None;
                p.row.items = None;
            }
            self.view.rows = self.plans.iter().map(|p| p.row.clone()).collect();
        }
    }
}
