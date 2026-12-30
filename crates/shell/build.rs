//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=AR");
    let mut r = winresource::WindowsResource::new();
    let ico = if std::path::Path::new("res/careydesk.ico").exists() { "res/careydesk.ico" } else { "res/smooth.ico" };
    r.set_icon(ico)
        .set_manifest_file("res/smooth.manifest")
        .set("ProductName", "CareyDesk")
        .set("ProductVersion", "2.31")
        .set("FileVersion", "2.31")
        .set("FileDescription", "CareyDesk - Floating Glass Desktop Shell")
        .set("LegalCopyright", "CareyDesk (based on Smooth, GPL-3.0-only)");
    if let Err(e) = r.compile() {
        panic!("Cannot embed CareyDesk resources: {e}");
    }
}
