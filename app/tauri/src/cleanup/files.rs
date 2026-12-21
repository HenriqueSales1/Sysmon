use super::{catalog::Target, walk, walk::Stats};
use std::{
    cell::RefCell,
    collections::HashSet,
    fs::{File, Metadata},
    hash::{BuildHasher, RandomState},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES,
};

#[derive(Default)]
pub(super) struct Inventory {
    key: RandomState,
    entries: HashSet<u64>,
}

impl Inventory {
    fn fingerprint(&self, path: &Path, md: &Metadata) -> Option<u64> {
        Some(
            self.key
                .hash_one((path, md.len(), md.created().ok()?, md.modified().ok()?)),
        )
    }

    pub(super) fn measure(targets: &[Target]) -> (Self, Stats) {
        let inventory = RefCell::new(Self::default());
        let mut stats = Stats::default();
        for t in targets {
            walk::visit(&t.path, &t.filter, t.min_age, &mut stats, &|path, md, s| {
                if !md.is_file() {
                    return;
                }
                let mut inv = inventory.borrow_mut();
                if let Some(key) = inv.fingerprint(path, md) {
                    if inv.entries.insert(key) {
                        s.files += 1;
                        s.bytes += md.len();
                    }
                } else {
                    s.skipped += 1;
                }
            });
        }
        (inventory.into_inner(), stats)
    }

    fn delete(&self, path: &Path) -> Option<u64> {
        let file = File::options()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .ok()?;
        let md = file.metadata().ok()?;
        if !md.is_file()
            || walk::is_reparse(&md)
            || md.permissions().readonly()
            || !self.entries.contains(&self.fingerprint(path, &md)?)
        {
            return None;
        }
        let handle = file.as_raw_handle();
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        unsafe {
            if GetFileInformationByHandle(handle, &mut info) == 0 || info.nNumberOfLinks != 1 {
                return None;
            }
            if SetFileInformationByHandle(
                handle,
                FileDispositionInfo,
                (&disposition as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of_val(&disposition) as u32,
            ) == 0
            {
                return None;
            }
        }
        drop(file);
        Some(md.len())
    }

    pub(super) fn remove(&self, targets: &[Target]) -> Stats {
        let mut stats = Stats::default();
        for t in targets {
            walk::visit(&t.path, &t.filter, t.min_age, &mut stats, &|path, md, s| {
                if md.is_file() {
                    if let Some(size) = self.delete(path) {
                        s.files += 1;
                        s.bytes += size;
                    }
                }
            });
        }
        stats.skipped = (self.entries.len() as u64).saturating_sub(stats.files);
        stats
    }
}
