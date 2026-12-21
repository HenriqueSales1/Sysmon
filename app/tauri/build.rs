use std::{env, fs, path::Path};

fn copy(dir: &str, files: &[&str], out: &Path) {
    for file in files {
        let source = Path::new(dir).join(file);
        println!("cargo:rerun-if-changed={}", source.display());
        fs::copy(source, out.join(file)).unwrap();
    }
}

fn main() {
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let out = Path::new(&root).join("dist");
    fs::create_dir_all(&out).unwrap();
    copy(
        "ui",
        &[
            "index.html",
            "vazio.html",
            "app.js",
            "desempenho.js",
            "processos.js",
            "aplicativos.js",
            "limpeza.js",
            "versao.js",
            "style.css",
            "utilities.css",
        ],
        &out,
    );
    copy(
        "../../assets/fonts",
        &["InstrumentSans.ttf", "MartianMono.ttf"],
        &out,
    );
    copy(
        "../../assets/icons",
        &[
            "cpu.svg",
            "gpu.svg",
            "memory-stick.svg",
            "hard-drive.svg",
            "chevron-right.svg",
            "activity.svg",
            "list.svg",
            "chevron-up.svg",
            "chevron-down.svg",
            "package-search.svg",
            "trash.svg",
            "panel-left-close.svg",
            "panel-left-open.svg",
            "sun.svg",
            "moon.svg",
            "download.svg",
            "refresh-cw.svg",
            "loader-circle.svg",
            "sysmon.png",
        ],
        &out,
    );
    if env::var_os("CARGO_FEATURE_DISTRIBUTION").is_some() {
        println!("cargo:rerun-if-changed=tauri.distribution.conf.json");
        println!("cargo:rerun-if-env-changed=SYSMON_PACKAGE_VERSION");
        let mut config: serde_json::Value =
            serde_json::from_str(include_str!("tauri.distribution.conf.json")).unwrap();
        if let Ok(version) = env::var("SYSMON_PACKAGE_VERSION") {
            config["version"] = version.into();
        }
        let config = config.to_string();
        env::set_var("TAURI_CONFIG", &config);
        println!("cargo:rustc-env=TAURI_CONFIG={config}");
    }
    tauri_build::build()
}
