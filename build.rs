//! Embute ícone, versão e manifesto no executável do Windows.

fn main() {
    println!("cargo::rerun-if-changed=assets");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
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
