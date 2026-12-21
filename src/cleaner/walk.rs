use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path};
use std::time::Duration;

pub(super) const MAX_DEPTH: usize = 48;

#[derive(Clone, Debug)]
pub enum Filter {
    All,
    NamePrefix(&'static [&'static str]),
}

impl Filter {
    pub fn matches(&self, name: &OsStr) -> bool {
        match self {
            Filter::All => true,
            Filter::NamePrefix(prefixes) => {
                let n = name.to_string_lossy().to_lowercase();
                prefixes.iter().any(|p| n.starts_with(p))
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub bytes: u64,
    pub files: u64,
    pub skipped: u64,
}

pub(super) fn is_reparse(md: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub fn is_safe_root(path: &Path) -> bool {
    path.is_absolute()
        && matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
                    | std::path::Prefix::UNC(..) | std::path::Prefix::VerbatimUNC(..))
        )
        && !path.components().any(|c| c == Component::ParentDir)
        && path
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .count()
            >= 2
}

pub fn is_plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|md| md.is_dir() && !is_reparse(&md))
        .unwrap_or(false)
}

fn too_recent(md: &fs::Metadata, min_age: Option<Duration>) -> bool {
    match min_age {
        None => false,
        Some(age) => match md.modified() {
            Ok(m) => m.elapsed().map(|e| e < age).unwrap_or(true),
            Err(_) => true,
        },
    }
}

pub(super) fn open_directory(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ,
    };

    let handle = File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = handle.metadata()?;
    if !metadata.is_dir() || is_reparse(&metadata) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    Ok(handle)
}

pub(super) fn lock_directory_path(path: &Path) -> io::Result<Vec<File>> {
    if !is_safe_root(path) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let ancestors: Vec<_> = path.ancestors().take_while(|p| p.has_root()).collect();
    ancestors.into_iter().rev().map(open_directory).collect()
}

pub(super) fn visit(
    dir: &Path,
    filter: &Filter,
    min_age: Option<Duration>,
    st: &mut Stats,
    entry_fn: &impl Fn(&Path, &fs::Metadata, &mut Stats),
) {
    let _parents = match lock_directory_path(dir) {
        Ok(parents) => parents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return,
        Err(_) => {
            st.skipped += 1;
            return;
        }
    };
    visit_inner(dir, filter, min_age, st, entry_fn, 0);
}

fn visit_inner(
    dir: &Path,
    filter: &Filter,
    min_age: Option<Duration>,
    st: &mut Stats,
    entry_fn: &impl Fn(&Path, &fs::Metadata, &mut Stats),
    depth: usize,
) {
    if depth > MAX_DEPTH {
        st.skipped += 1;
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        st.skipped += 1;
        return;
    };
    for entry in rd {
        let Ok(entry) = entry else {
            st.skipped += 1;
            continue;
        };
        let path = entry.path();
        let Ok(md) = fs::symlink_metadata(&path) else {
            st.skipped += 1;
            continue;
        };
        if is_reparse(&md) {
            continue;
        }
        if md.is_dir() {
            if let Ok(guard) = open_directory(&path) {
                visit_inner(&path, filter, min_age, st, entry_fn, depth + 1);
                drop(guard);
                if matches!(filter, Filter::All) {
                    entry_fn(&path, &md, st);
                }
            } else {
                st.skipped += 1;
            }
        } else if md.is_file() {
            if !filter.matches(&entry.file_name()) || too_recent(&md, min_age) {
                continue;
            }
            entry_fn(&path, &md, st);
        }
    }
}
pub(super) fn measure(dir: &Path, filter: &Filter, min_age: Option<Duration>, st: &mut Stats) {
    visit(dir, filter, min_age, st, &|_, md, stats| {
        if md.is_file() {
            stats.bytes += md.len();
            stats.files += 1;
        }
    });
}
