fn main() {
    // Share the core codec and its tests without pulling the desktop shell into this workspace.
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::create_dir_all(out.join("converter")).unwrap();
    for (src, dst) in [("converter.rs", "converter/mod.rs"), ("converter/tests.rs", "converter/tests.rs")] {
        let source = format!("../../crates/core/src/{src}");
        println!("cargo:rerun-if-changed={source}");
        std::fs::copy(source, out.join(dst)).unwrap();
    }
    std::fs::write(out.join("modules.rs"), "mod converter;").unwrap();
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
}
