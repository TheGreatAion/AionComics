// mk7z <out.7z> <folder>: everything in <folder>, by its path inside it.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (out, dir) = (std::path::Path::new(&a[1]), std::path::Path::new(&a[2]));
    let mut w = sevenz_rust2::ArchiveWriter::create(out).unwrap();
    let mut stack = vec![dir.to_path_buf()];
    let mut files = Vec::new();
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            if e.path().is_dir() { stack.push(e.path()) } else { files.push(e.path()) }
        }
    }
    files.sort();
    for f in files {
        let name = f.strip_prefix(dir).unwrap().to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
        w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(&name), Some(std::fs::File::open(&f).unwrap())).unwrap();
    }
    w.finish().unwrap();
}
