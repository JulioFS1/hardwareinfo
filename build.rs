//! Embute ícone, versão e manifesto no executável do Windows.

fn main() {
    println!("cargo::rerun-if-changed=assets");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    // As DLLs do Windows só são procuradas em System32, e não na pasta do
    // programa, onde alguém poderia plantar uma falsa.
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo::rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/icon.ico")
        .set_manifest_file("assets/app.manifest")
        .set("ProductName", "Hardware Monitor")
        .set("FileDescription", "Hardware Monitor");
    if let Err(error) = resource.compile() {
        panic!("falha ao gerar os recursos do Windows: {error}");
    }
}
