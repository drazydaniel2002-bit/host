//! El icono y los datos del `.exe`.
fn main() {
    println!("cargo:rerun-if-changed=assets/majestic-host.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut recurso = winresource::WindowsResource::new();
        recurso
            .set_icon("assets/majestic-host.ico")
            .set("ProductName", "Majestic Host")
            .set("FileDescription", "Majestic Host")
            .set("LegalCopyright", "LGPL-3.0-or-later");
        if let Err(e) = recurso.compile() {
            println!("cargo:warning=sin icono: {e}");
        }
    }
}
