//! Windows Explorer thumbnail provider DLL for `.cbz`, `.cbr`, and `.cb7` comic archives.

#[cfg(windows)]
pub mod com;
pub mod cover;
pub mod register;
