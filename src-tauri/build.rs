fn main() {
    let _ = std::fs::create_dir_all("gen/thumb");
    tauri_build::build()
}
