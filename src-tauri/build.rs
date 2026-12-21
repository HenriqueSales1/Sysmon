use std::{env, fs, path::Path};

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").unwrap();
    let root = Path::new(&manifest).parent().unwrap();
    let out = root.join("dist");
    let files = root.join("ui/files.json");
    println!("cargo:rerun-if-changed={}", files.display());
    let files: Vec<String> = serde_json::from_str(&fs::read_to_string(files).unwrap()).unwrap();
    fs::create_dir_all(&out).unwrap();
    for file in files {
        let source = root.join(file);
        println!("cargo:rerun-if-changed={}", source.display());
        fs::copy(&source, out.join(source.file_name().unwrap())).unwrap();
    }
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
