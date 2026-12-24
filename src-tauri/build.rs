fn main() {
    let _ = std::fs::create_dir_all("gen/thumb");
    let bundle = "gen/panels/bundle";
    std::fs::create_dir_all(bundle).unwrap();
    println!("cargo:rerun-if-changed=gen/panels");
    println!("cargo:rustc-check-cfg=cfg(panel_lock)");
    let files = ["kilo89.pack", "aion-panels.exe", "onnxruntime.dll", "DirectML.dll", "LICENSES.txt", "KILO89-LICENSE.txt"];
    let mut count = 0;
    for entry in std::fs::read_dir(bundle).unwrap() {
        let entry = entry.unwrap();
        assert!(
            entry.file_type().unwrap().is_file() && files.contains(&entry.file_name().to_str().unwrap()),
            "unexpected panel resource: {:?}",
            entry.path()
        );
        count += 1;
    }
    // Neither the model nor the part that opens it is in the repository: a build from there has neither.
    if count > 0 {
        assert_eq!(count, files.len(), "incomplete panel bundle");
        let lock = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("gen/panels/lock/reader.rs");
        assert!(lock.is_file(), "rebuild the panel bundle");
        println!("cargo:rustc-cfg=panel_lock");
        println!("cargo:rustc-env=PANEL_LOCK={}", lock.display());
    }
    tauri_build::build()
}
