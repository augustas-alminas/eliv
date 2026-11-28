use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_embedded_ui)");
    let dist = Path::new("../../web/apps/eliv-web/dist");
    println!("cargo::rerun-if-changed={}", dist.display());
    println!("cargo::rerun-if-changed={}", dist.join("index.html").display());
    println!("cargo::rerun-if-changed={}", dist.join("assets").display());
    if dist.join("index.html").is_file() {
        println!("cargo::rustc-cfg=has_embedded_ui");
    }
}
