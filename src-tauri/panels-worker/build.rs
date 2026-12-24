fn main() {
    // The part that opens the model isn't in the repository.
    let lock = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("gen/panels/lock/helper.rs");
    println!("cargo:rustc-check-cfg=cfg(panel_lock)");
    println!("cargo:rerun-if-changed={}", lock.display());
    if lock.is_file() {
        println!("cargo:rustc-cfg=panel_lock");
        println!("cargo:rustc-env=PANEL_LOCK={}", lock.display());
    }
}
