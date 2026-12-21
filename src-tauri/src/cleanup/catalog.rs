use super::walk::{self, Filter, Stats};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub const BROWSER_CACHE: &str = "browsers";

pub(super) const CHROMIUM_PROFILES: &[(&str, &str)] = &[
    ("chrome.exe", "Google/Chrome/User Data"),
    ("msedge.exe", "Microsoft/Edge/User Data"),
    ("brave.exe", "BraveSoftware/Brave-Browser/User Data"),
];

pub(super) const FIREFOX_PROFILES: &[(&str, &str)] = &[
    ("firefox.exe", "Mozilla/Firefox/Profiles"),
    ("zen.exe", "zen/Profiles"),
];

const DAY: Duration = Duration::from_secs(86_400);

#[derive(Clone, Debug)]
pub struct Target {
    pub path: PathBuf,
    pub filter: Filter,
    pub min_age: Option<Duration>,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Folders(Vec<Target>),
    RecycleBin,
}

#[derive(Clone, Debug)]
pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub needs_admin: bool,
    pub default_on: bool,
    pub kind: Kind,
}

pub(super) fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn target(path: PathBuf, filter: Filter, min_age: Option<Duration>) -> Option<Target> {
    walk::is_safe_root(&path).then_some(Target {
        path,
        filter,
        min_age,
    })
}

fn push_all(v: &mut Vec<Target>, path: PathBuf, min_age: Option<Duration>) {
    if let Some(t) = target(path, Filter::All, min_age) {
        v.push(t);
    }
}

fn profile_dirs(dir: &Path, skipped: &mut u64) -> Vec<PathBuf> {
    let _parents = match walk::lock_directory_path(dir) {
        Ok(guards) => guards,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => {
            *skipped += 1;
            return Vec::new();
        }
    };
    let Ok(entries) = fs::read_dir(dir) else {
        *skipped += 1;
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let Ok(entry) = entry else {
                *skipped += 1;
                return None;
            };
            let path = entry.path();
            match fs::symlink_metadata(&path) {
                Ok(md) if md.is_dir() && !walk::is_reparse(&md) => Some(path),
                Err(_) => {
                    *skipped += 1;
                    None
                }
                _ => None,
            }
        })
        .collect()
}

fn chromium_cache(user_data: PathBuf, v: &mut Vec<Target>, skipped: &mut u64) {
    for profile in profile_dirs(&user_data, skipped) {
        let name = profile
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name == "Default" || name.starts_with("Profile ") {
            for sub in ["Cache", "Code Cache", "GPUCache"] {
                push_all(v, profile.join(sub), None);
            }
        }
    }
}

pub(super) fn system_categories(
    windir: Option<PathBuf>,
    program_data: Option<PathBuf>,
) -> [Category; 3] {
    let mut t = Vec::new();
    if let Some(w) = &windir {
        push_all(&mut t, w.join("Temp"), Some(DAY));
    }
    let temp_windows = Category {
        id: "temp_windows",
        name: "Temporários do Windows",
        desc: "Pasta Windows\\Temp (arquivos com mais de 1 dia).",
        needs_admin: true,
        default_on: true,
        kind: Kind::Folders(t),
    };

    let mut t = Vec::new();
    if let Some(w) = &windir {
        push_all(
            &mut t,
            w.join("SoftwareDistribution").join("Download"),
            None,
        );
    }
    let winupdate = Category {
        id: "winupdate",
        name: "Cache do Windows Update",
        desc: "Pacotes já baixados de atualizações (SoftwareDistribution\\Download).",
        needs_admin: true,
        default_on: true,
        kind: Kind::Folders(t),
    };

    let mut t = Vec::new();
    if let Some(p) = &program_data {
        for sub in ["ReportArchive", "ReportQueue", "Temp"] {
            push_all(
                &mut t,
                p.join("Microsoft").join("Windows").join("WER").join(sub),
                None,
            );
        }
    }
    if let Some(w) = &windir {
        push_all(&mut t, w.join("Minidump"), None);
    }
    let wer_system = Category {
        id: "wer_system",
        name: "Relatórios de erro e despejos (sistema)",
        desc: "Relatórios do sistema e minidumps de travamentos (Windows\\Minidump).",
        needs_admin: true,
        default_on: true,
        kind: Kind::Folders(t),
    };
    [temp_windows, winupdate, wer_system]
}

pub fn discover() -> (Vec<Category>, u64) {
    let mut skipped = 0;
    let local = env_path("LOCALAPPDATA");
    let windir = env_path("SystemRoot");
    let program_data = env_path("ProgramData");
    let [temp_windows, winupdate, wer_system] = system_categories(windir, program_data);
    let mut cats = Vec::new();

    let mut t = Vec::new();
    let temp = std::env::temp_dir();
    let leaf = temp
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if leaf == "temp" || leaf == "tmp" {
        push_all(&mut t, temp, Some(DAY));
    }
    cats.push(Category {
        id: "temp_user",
        name: "Temporários do usuário",
        desc: "Arquivos da pasta temporária do usuário com mais de 1 dia.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    cats.push(temp_windows);

    let mut t = Vec::new();
    if let Some(l) = &local {
        if let Some(x) = target(
            l.join("Microsoft").join("Windows").join("Explorer"),
            Filter::NamePrefix(&["thumbcache_", "iconcache_"]),
            None,
        ) {
            t.push(x);
        }
    }
    cats.push(Category {
        id: "thumbs",
        name: "Cache de miniaturas e ícones",
        desc: "O Explorer recria o cache sozinho; arquivos em uso são pulados.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    cats.push(winupdate);

    cats.push(Category {
        id: "recycle",
        name: "Lixeira",
        desc: "Esvazia a Lixeira de todas as unidades. Não dá para desfazer.",
        needs_admin: false,
        default_on: false,
        kind: Kind::RecycleBin,
    });

    let mut t = Vec::new();
    if let Some(l) = &local {
        for &(_, user_data) in CHROMIUM_PROFILES {
            chromium_cache(l.join(user_data), &mut t, &mut skipped);
        }
        for &(_, profiles) in FIREFOX_PROFILES {
            for profile in profile_dirs(&l.join(profiles), &mut skipped) {
                push_all(&mut t, profile.join("cache2"), None);
            }
        }
    }
    cats.push(Category {
        id: BROWSER_CACHE,
        name: "Cache dos navegadores",
        desc: "O cache só é limpo após confirmar que os navegadores compatíveis foram fechados.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    let mut t = Vec::new();
    if let Some(l) = &local {
        for sub in ["ReportArchive", "ReportQueue", "Temp"] {
            push_all(
                &mut t,
                l.join("Microsoft").join("Windows").join("WER").join(sub),
                None,
            );
        }
        push_all(&mut t, l.join("CrashDumps"), None);
    }
    cats.push(Category {
        id: "wer_user",
        name: "Relatórios de erro e despejos (usuário)",
        desc: "Relatórios do Windows Error Reporting e CrashDumps do usuário.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    cats.push(wer_system);

    let mut t = Vec::new();
    if let Some(l) = &local {
        push_all(&mut t, l.join("D3DSCache"), None);
        push_all(&mut t, l.join("NVIDIA").join("DXCache"), None);
        push_all(&mut t, l.join("NVIDIA").join("GLCache"), None);
        push_all(&mut t, l.join("AMD").join("DxCache"), None);
    }
    cats.push(Category {
        id: "shaders",
        name: "Cache de shaders (jogos)",
        desc: "Opcional: os jogos podem ficar mais lentos na primeira abertura enquanto recriam o cache.",
        needs_admin: false,
        default_on: false,
        kind: Kind::Folders(t),
    });

    (cats, skipped)
}

pub fn estimate(category: &Category) -> Option<Stats> {
    match &category.kind {
        Kind::Folders(targets) => {
            let mut stats = Stats::default();
            for target in targets {
                walk::measure(&target.path, &target.filter, target.min_age, &mut stats);
            }
            Some(stats)
        }
        Kind::RecycleBin => crate::sysutil::recycle_bin_info().map(|(bytes, files)| Stats {
            bytes,
            files,
            skipped: 0,
        }),
    }
}
