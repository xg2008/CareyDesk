use std::{env, fs, path::PathBuf};

fn main() {
    for name in ["CAREY_SETUP_ZIP", "WINDRES", "AR"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    for file in ["setup.rc", "../shell/res/smooth.manifest", "../../assets/careydesk.ico"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("payload.zip");
    if let Some(path) = env::var_os("CAREY_SETUP_ZIP") {
        println!("cargo:rerun-if-changed={}", path.to_string_lossy());
        fs::copy(path, dest).unwrap();
    } else {
        // Workspace builds and tests have no staged binaries and must never install.
        fs::write(dest, []).unwrap();
    }
    winresource::WindowsResource::new()
        .set_icon("../../assets/careydesk.ico")
        .set_manifest_file("../shell/res/smooth.manifest")
        .set("ProductName", "CareyDesk")
        .set("FileDescription", "CareyDesk Setup")
        .set("FileVersion", concat!(env!("CARGO_PKG_VERSION"), ".0"))
        .append_rc_content(include_str!("setup.rc"))
        .compile()
        .unwrap();
}
