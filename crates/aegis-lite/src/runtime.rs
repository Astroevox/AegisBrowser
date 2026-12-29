//! Protezione dei segreti senza DPAPI: AES-256-GCM con una chiave casuale tenuta
//! in un file leggibile solo dall'utente. Protegge da copie del solo file di
//! configurazione, non da un programma che gira con lo stesso account.
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use std::{
    fs, io,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

fn key_file() -> PathBuf {
    crate::data_dir().join("device.key")
}

fn key() -> io::Result<LessSafeKey> {
    let path = key_file();
    let raw = match fs::read(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => create(&path)?,
        Err(error) => return Err(error),
    };
    let key = UnboundKey::new(&AES_256_GCM, &raw).map_err(|_| broken())?;
    Ok(LessSafeKey::new(key))
}

fn create(path: &PathBuf) -> io::Result<Vec<u8>> {
    let mut raw = vec![0; 32];
    SystemRandom::new().fill(&mut raw).map_err(|_| broken())?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(path) {
        Ok(mut file) => {
            file.write_all(&raw)?;
            Ok(raw)
        }
        // Creata nel frattempo da un'altra finestra: vale quella.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => fs::read(path),
        Err(error) => Err(error),
    }
}

fn broken() -> io::Error {
    io::Error::other("chiave di protezione non valida")
}

pub fn protect(secret: &[u8]) -> io::Result<Vec<u8>> {
    let mut nonce = [0; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).map_err(|_| broken())?;
    let mut sealed = secret.to_vec();
    key()?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut sealed,
        )
        .map_err(|_| broken())?;
    Ok([nonce.to_vec(), sealed].concat())
}

pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
    let (nonce, sealed) = data.split_first_chunk::<NONCE_LEN>().ok_or_else(broken)?;
    let mut body = sealed.to_vec();
    let plain = key()?
        .open_in_place(
            Nonce::assume_unique_for_key(*nonce),
            Aad::empty(),
            &mut body,
        )
        .map_err(|_| broken())?;
    Ok(plain.to_vec())
}

/// Copia un segreto. Il numero distingue le copie: l'attesa di una vecchia non
/// deve svuotare quella nuova.
pub fn copy_secret(text: &str) -> io::Result<u32> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    clipboard::write(text).map(|()| NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Svuota gli appunti se contengono ancora lo stesso segreto.
pub fn clear_secret(_ticket: u32, text: &str) {
    if clipboard::read().as_deref() == Some(text) {
        let _ = clipboard::write("");
    }
}

#[cfg(target_os = "linux")]
mod clipboard {
    fn board() -> gtk::Clipboard {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD)
    }
    pub fn write(text: &str) -> std::io::Result<()> {
        board().set_text(text);
        Ok(())
    }
    pub fn read() -> Option<String> {
        board().wait_for_text().map(|text| text.to_string())
    }
}

/// Il testo passa dallo standard input: non compare tra gli argomenti.
#[cfg(target_os = "macos")]
mod clipboard {
    use std::{
        io::{self, Write},
        process::{Command, Stdio},
    };
    pub fn write(text: &str) -> io::Result<()> {
        let mut copy = Command::new("/usr/bin/pbcopy")
            .env("LC_CTYPE", "UTF-8")
            .stdin(Stdio::piped())
            .spawn()?;
        if let Some(mut input) = copy.stdin.take() {
            input.write_all(text.as_bytes())?;
        }
        copy.wait().map(drop)
    }
    pub fn read() -> Option<String> {
        let output = Command::new("/usr/bin/pbpaste")
            .env("LC_CTYPE", "UTF-8")
            .output()
            .ok()?;
        String::from_utf8(output.stdout).ok()
    }
}

/// Su Windows questo programma si compila solo per provare il guscio comune.
#[cfg(windows)]
mod clipboard {
    pub fn write(_: &str) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn read() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tampering() {
        let sealed = protect(b"segreto").unwrap();
        assert_ne!(sealed, b"segreto");
        assert_eq!(unprotect(&sealed).unwrap(), b"segreto");
        let mut other = sealed.clone();
        *other.last_mut().unwrap() ^= 1;
        assert!(unprotect(&other).is_err());
    }
}
