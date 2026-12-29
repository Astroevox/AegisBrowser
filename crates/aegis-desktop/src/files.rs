//! Scrittura dei file di configurazione.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

/// Scrive accanto e sostituisce: chi legge trova il file vecchio o quello nuovo.
pub fn replace(path: &Path, body: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(body)?;
    file.as_file().sync_all()?;
    file.persist(path).map(drop).map_err(|e| e.error)
}
