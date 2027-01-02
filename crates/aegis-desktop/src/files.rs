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
    // Su Windows la sostituzione fallisce finché un altro programma (antivirus,
    // indicizzazione, un'altra finestra che legge) tiene aperto il file: si riprova.
    let mut tries = 0;
    loop {
        match file.persist(path) {
            Ok(_) => return Ok(()),
            Err(error)
                if tries < 40
                    && (error.error.kind() == io::ErrorKind::PermissionDenied
                        // ERROR_SHARING_VIOLATION
                        || error.error.raw_os_error() == Some(32)) =>
            {
                tries += 1;
                file = error.file;
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(error) => return Err(error.error),
        }
    }
}
