#[cfg(test)]
use super::walk::is_safe_root;
use super::walk::{
    self, is_reparse, lock_directory_path, open_directory, Filter, Stats, MAX_DEPTH,
};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{Duration, SystemTime};

pub fn sweep(dir: &Path, filter: &Filter, min_age: Option<Duration>, delete: bool, st: &mut Stats) {
    if !delete {
        walk::measure(dir, filter, min_age, st);
        return;
    }
    walk::visit(dir, filter, min_age, st, &|path, md, stats| {
        if md.is_dir() {
            let _ = fs::remove_dir(path);
        } else if !md.permissions().readonly() && fs::remove_file(path).is_ok() {
            stats.bytes += md.len();
            stats.files += 1;
        } else {
            stats.skipped += 1;
        }
    });
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirInfo {
    pub bytes: u64,
    pub files: u64,
    pub newest: Option<SystemTime>,
    pub truncated: bool,
    pub entries: u64,
    pub fingerprint: u64,
}

pub fn dir_info(dir: &Path, max_files: u64) -> DirInfo {
    let mut info = DirInfo::default();
    if let Ok(_parents) = lock_directory_path(dir) {
        if record(dir, &mut info).is_some() {
            dir_info_inner(dir, max_files, &mut info, 0);
        }
    } else {
        info.truncated = true;
    }
    info
}

fn record(path: &Path, info: &mut DirInfo) -> Option<fs::Metadata> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(md) if !is_reparse(&md) => md,
        _ => {
            info.truncated = true;
            return None;
        }
    };
    let (Ok(created), Ok(modified)) = (metadata.created(), metadata.modified()) else {
        info.truncated = true;
        return None;
    };
    let mut hasher = DefaultHasher::new();
    (
        path,
        metadata.is_dir(),
        metadata.len(),
        created,
        modified,
        metadata.permissions().readonly(),
    )
        .hash(&mut hasher);
    info.fingerprint ^= hasher.finish();
    info.entries += 1;
    Some(metadata)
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
        if info.entries >= max_files {
            info.truncated = true;
            return;
        }
        let Ok(entry) = entry else {
            info.truncated = true;
            return;
        };
        let path = entry.path();
        let Some(md) = record(&path, info) else {
            return;
        };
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
        f.set_modified(SystemTime::now() - Duration::from_secs(days * 86_400))
            .unwrap();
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
        sweep(
            &d,
            &Filter::All,
            Some(Duration::from_secs(86_400)),
            true,
            &mut st,
        );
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
        sweep(
            &d,
            &Filter::NamePrefix(&["thumbcache_", "iconcache_"]),
            None,
            true,
            &mut st,
        );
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
        let installed = vec![
            norm("7-Zip 23.01 (x64)"),
            norm("Mozilla Firefox"),
            norm("Valve"),
        ];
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
