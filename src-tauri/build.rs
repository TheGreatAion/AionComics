fn main() {
    let _ = std::fs::create_dir_all("gen/thumb");
    let _ = std::fs::create_dir_all("gen/panels");
    tauri_build::build()
}
