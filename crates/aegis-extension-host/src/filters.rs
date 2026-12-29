//! Motore di filtri letto da un file mappato in memoria.
//!
//! Le regole restano nella cache dei file di Windows, condivise tra le finestre
//! di Aegis: non occupano RAM privata del processo.
use adblock::Engine;
use memmap2::Mmap;
use std::{
    fs::{File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};

const FILE_SHARE_READ: u32 = 1;

struct Mapped {
    map: Mmap,
    // Tenuto aperto: finché esiste, nessuno può scrivere o cancellare il file.
    _file: File,
}

impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        &self.map
    }
}

/// `None` se il file manca, è rovinato o viene da un formato diverso.
pub fn open_engine(path: &Path) -> Option<Engine> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .ok()?;
    // SAFETY: il file è aperto senza condivisione in scrittura, quindi il
    // contenuto non cambia finché la mappa esiste.
    let map = unsafe { Mmap::map(&file) }.ok()?;
    let mut engine = Engine::default();
    // SAFETY: `Mapped` restituisce sempre gli stessi byte, immutabili (vedi sopra).
    unsafe { engine.deserialize_from_owner(Mapped { map, _file: file }) }.ok()?;
    Some(engine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use adblock::{FilterSet, lists::ParseOptions, request::Request};

    #[test]
    fn maps_and_rejects_damaged_files() {
        let folder = std::env::temp_dir().join(format!("aegis-filters-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("engine.dat");
        let mut set = FilterSet::new(false);
        set.add_filter_list("||ads.test^\n".into(), ParseOptions::default());
        let mut bytes = Engine::new_with_filter_set(set).serialize();
        std::fs::write(&path, &bytes).unwrap();
        let engine = open_engine(&path).unwrap();
        let request = |url| Request::new(url, "https://a.test/", "script", "get").unwrap();
        let hit = engine.check_network_request(&request("https://ads.test/x.js"));
        assert!(hit.should_block());
        // Due finestre leggono lo stesso file; nessuno può modificarlo.
        assert!(open_engine(&path).is_some());
        assert!(std::fs::write(&path, b"x").is_err());
        assert!(std::fs::remove_file(&path).is_err());
        drop(engine);
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        assert!(open_engine(&path).is_none());
        std::fs::write(&path, b"").unwrap();
        assert!(open_engine(&path).is_none());
        assert!(open_engine(&folder.join("manca.dat")).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
