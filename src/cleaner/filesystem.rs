     use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path};
use std::time::{Duration, SystemTime};

const MAX_DEPTH: usize = 48;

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

fn is_reparse(md: &fs::Metadata) -> bool {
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
    fs::symlink_metadata(path).map(|md| md.is_dir() && !is_reparse(&md)).unwrap_or(false)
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

fn open_directory(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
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

 pub fn sweep(dir: &Path, filter: &Filter, min_age: Option<Duration>, delete: bool, st: &mut Stats) {
    let _parents = match lock_directory_path(dir) {
        Ok(parents) => parents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return,
        Err(_) => {
            st.skipped += 1;
            return;
        }
    };
    sweep_inner(dir, filter, min_age, delete, st, 0);
}

fn sweep_inner(
    dir: &Path,
    filter: &Filter,
    min_age: Option<Duration>,
    delete: bool,
    st: &mut Stats,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        st.skipped += 1;
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(md) = fs::symlink_metadata(&path) else { continue };
        if is_reparse(&md) {
            continue;
        }
        if md.is_dir() {
            if let Ok(guard) = open_directory(&path) {
                sweep_inner(&path, filter, min_age, delete, st, depth + 1);
                drop(guard);
                if delete && matches!(filter, Filter::All) {
                    let _ = fs::remove_dir(&path);
                }
            } else {
                st.skipped += 1;
            }
        } else if md.is_file() {
            if !filter.matches(&entry.file_name()) || too_recent(&md, min_age) {
                continue;
            }
            let size = md.len();
            if !delete || (!md.permissions().readonly() && fs::remove_file(&path).is_ok()) {
                st.bytes += size;
                st.files += 1;
            } else {
                st.skipped += 1;
            }
        }
    }
}


#[derive(Clone, Debug, Default)]
pub struct DirInfo {
    pub bytes: u64,
    pub files: u64,
    pub newest: Option<SystemTime>,
    pub truncated: bool,
}

 pub fn dir_info(dir: &Path, max_files: u64) -> DirInfo {
    let mut info = DirInfo::default();
    if let Ok(_parents) = lock_directory_path(dir) {
        dir_info_inner(dir, max_files, &mut info, 0);
    } else {
        info.truncated = true;
    }
    info
}

fn dir_info_inner(dir: &Path, max_files: u64, info: &mut DirInfo, depth: usize) {
    if depth > MAX_DEPTH {
        info.truncated = true;
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        info.truncated = true;
        return;
    };
    for entry in rd {
        if info.files >= max_files {
            info.truncated = true;
            return;
        }
        let Ok(entry) = entry else {
            info.truncated = true;
            return;
        };
        let path = entry.path();
        let Ok(md) = fs::symlink_metadata(&path) else {
            info.truncated = true;
            return;
        };
        if is_reparse(&md) {
            info.truncated = true;
            return;
        }
        if md.is_dir() {
            if let Ok(_guard) = open_directory(&path) {
                dir_info_inner(&path, max_files, info, depth + 1);
            } else {
                info.truncated = true;
            }
            if info.truncated {
                return;
            }
        } else if md.is_file() {
            info.bytes += md.len();
            info.files += 1;
            if let Ok(m) = md.modified() {
                if info.newest.is_none_or(|n| m > n) {
                    info.newest = Some(m);
                }
            }
        }
    }
}

 pub fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

  pub fn matches_installed(folder: &str, installed: &[String]) -> bool {
    if folder.len() < 4 {
        return true;
    }
    installed
        .iter()
        .any(|i| i.contains(folder) || (i.len() >= 4 && folder.contains(i.as_str())))
}

pub fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    let b = b as f64;
    if b >= KB * KB * KB {
        format!("{:.2} GB", b / (KB * KB * KB))
    } else if b >= KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{b:.0} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("sysmon_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write(p: &Path, n: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        File::create(p).unwrap().write_all(&vec![b'x'; n]).unwrap();
    }

    fn set_old(p: &Path, days: u64) {
        let f = File::options().write(true).open(p).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(days * 86_400)).unwrap();
    }

    #[test]
    fn scan_counts_without_deleting() {
        let d = tmp("scan");
        write(&d.join("a.txt"), 100);
        write(&d.join("sub/b.txt"), 50);
        let mut st = Stats::default();
        sweep(&d, &Filter::All, None, false, &mut st);
        assert_eq!((st.bytes, st.files), (150, 2));
        assert!(d.join("a.txt").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn delete_removes_files_and_empty_dirs_but_keeps_root() {
        let d = tmp("del");
        write(&d.join("a.txt"), 10);
        write(&d.join("sub/deep/b.txt"), 20);
        let mut st = Stats::default();
        sweep(&d, &Filter::All, None, true, &mut st);
        assert_eq!((st.bytes, st.files, st.skipped), (30, 2, 0));
        assert!(d.exists());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn min_age_skips_recent_files() {
        let d = tmp("age");
        write(&d.join("old.tmp"), 10);
        set_old(&d.join("old.tmp"), 5);
        write(&d.join("new.tmp"), 10);
        let mut st = Stats::default();
        sweep(&d, &Filter::All, Some(Duration::from_secs(86_400)), true, &mut st);
        assert_eq!(st.files, 1);
        assert!(!d.join("old.tmp").exists());
        assert!(d.join("new.tmp").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn prefix_filter_only_touches_matching_files_and_keeps_dirs() {
        let d = tmp("prefix");
        write(&d.join("thumbcache_32.db"), 10);
        write(&d.join("ICONCACHE_16.db"), 10);
        write(&d.join("other.db"), 10);
        fs::create_dir_all(d.join("emptydir")).unwrap();
        let mut st = Stats::default();
        sweep(&d, &Filter::NamePrefix(&["thumbcache_", "iconcache_"]), None, true, &mut st);
        assert_eq!(st.files, 2);
        assert!(d.join("other.db").exists());
        assert!(d.join("emptydir").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn junction_in_cleanup_root_preserves_external_files() {
        let outside = tmp("junction_destination");
        write(&outside.join("nested/marker"), 10);
        let root = tmp("junction_parent");
        let link = root.join("link");
        junction::create(&outside, &link).unwrap();

        for target in [&link, &link.join("nested")] {
            let mut stats = Stats::default();
            sweep(target, &Filter::All, None, true, &mut stats);
            assert_eq!(stats.files, 0);
            assert_eq!(stats.skipped, 1);
            assert!(dir_info(target, 100).truncated);
        }
        assert!(outside.join("nested/marker").exists());
        junction::delete(&link).unwrap();
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn read_only_file_keeps_its_attributes() {
        let root = tmp("read_only");
        let marker = root.join("marker");
        write(&marker, 8);
        let original = fs::metadata(&marker).unwrap().permissions();
        let mut permissions = original.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&marker, permissions).unwrap();
        let mut stats = Stats::default();
        sweep(&root, &Filter::All, None, true, &mut stats);
        assert_eq!((stats.files, stats.skipped), (0, 1));
        assert!(fs::metadata(&marker).unwrap().permissions().readonly());
        fs::set_permissions(&marker, original).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn safe_root_rules() {
        assert!(!is_safe_root(Path::new(r"relativo\pasta")));
        assert!(!is_safe_root(Path::new(r"C:\")));
        assert!(!is_safe_root(Path::new(r"C:\Windows")));
        assert!(!is_safe_root(Path::new(r"\\server\share\pasta")));
        assert!(!is_safe_root(Path::new(r"C:\Users\..\Windows\Temp")));
        assert!(!is_safe_root(Path::new(r"\\.\C:\Windows\Temp")));
        assert!(is_safe_root(Path::new(r"C:\Windows\Temp")));
        assert!(is_safe_root(Path::new(r"\\server\share\pasta\sub")));
    }

    #[test]
    fn orphan_name_matching() {
        let installed = vec![norm("7-Zip 23.01 (x64)"), norm("Mozilla Firefox"), norm("Valve")];
        assert!(matches_installed(&norm("7-Zip"), &installed));
        assert!(matches_installed(&norm("Firefox"), &installed));
        assert!(matches_installed(&norm("Valve Corporation"), &installed));
        assert!(!matches_installed(&norm("ProgramaRemovidoXyz"), &installed));
        assert!(matches_installed(&norm("ab"), &installed));
    }

    #[test]
    fn dir_info_reports_newest() {
        let d = tmp("info");
        write(&d.join("a.bin"), 10);
        set_old(&d.join("a.bin"), 400);
        write(&d.join("s/b.bin"), 5);
        let info = dir_info(&d, 1000);
        assert_eq!((info.bytes, info.files), (15, 2));
        assert!(info.newest.unwrap().elapsed().unwrap() < Duration::from_secs(3600));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn bytes_format() {
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2 KB");
        assert_eq!(fmt_bytes(5 * 1024 * 1024), "5.0 MB");
    }
}