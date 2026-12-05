//! En Windows pone el icono y los datos del programa dentro del .exe
//! (lo que se ve en el Explorador y en Propiedades → Detalles).

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "L4D2MM")
            .set("FileDescription", "L4D2MM - L4D2 Mod Merger")
            .set("LegalCopyright", "GPL-3.0");
        if let Err(e) = res.compile() {
            // Sin las herramientas de recursos de Windows el programa igual compila, solo sin icono.
            println!("cargo:warning=no se pudo poner el icono al .exe: {e}");
        }
    }
}
