//! The memory map of the window's saved picture (`viz_snapshot.bin`) for [`super`].
#![allow(unsafe_code, reason = "a memory map is unsafe by signature")]

/// Maps an open file read-only.
pub fn map_file(f: &std::fs::File) -> std::io::Result<memmap2::Mmap> {
    // SAFETY: the file is private to this user (mode 600 in the record folder) and this service is
    // its only writer; `store` never writes into it or truncates it but replaces it by a rename, so
    // the pages of a mapped file stay what they were for as long as the map lives.
    unsafe { memmap2::Mmap::map(f) }
}
