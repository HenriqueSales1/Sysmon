fn main() {
    println!("cargo:rerun-if-changed=assets/sysmon.rc");
    println!("cargo:rerun-if-changed=assets/sysmon.manifest");
    println!("cargo:rerun-if-changed=../../assets/sysmon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/sysmon.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
