//! Screenshot dell'intera pagina: nome e salvataggio del file, uguali su
//! Windows, Linux e macOS. La cattura vera la fa il motore di ogni sistema.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Pagine più alte di così vengono tagliate: oltre, i motori falliscono o
/// producono immagini di centinaia di MB.
pub const MAX_HEIGHT: u32 = 16_384;

/// "Screenshot example.org 2027-01-01 22.40.12.png". Data e ora arrivano dalla
/// barra, che conosce il fuso dell'utente; qui si tengono solo caratteri sicuri.
pub fn name(url: &str, stamp: &str) -> String {
    let host = url
        .split_once("://")
        .map_or("", |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("")
        .trim_start_matches("www.");
    let host: String = host
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .take(80)
        .collect();
    let stamp: String = stamp
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ' '))
        .take(20)
        .collect();
    let parts: Vec<&str> = ["Screenshot", host.as_str(), stamp.trim()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    format!("{}.png", parts.join(" "))
}

/// Scrive il PNG nella cartella senza mai sovrascrivere: "nome (1).png" se c'è già.
pub fn save(folder: &Path, name: &str, png: &[u8]) -> io::Result<PathBuf> {
    if !png.starts_with(b"\x89PNG") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "non è un PNG"));
    }
    std::fs::create_dir_all(folder)?;
    let stem = name.strip_suffix(".png").unwrap_or(name);
    for n in 0..1000 {
        let file = if n == 0 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} ({n}).png"))
        };
        match OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(mut out) => {
                if let Err(error) = out.write_all(png) {
                    drop(out);
                    let _ = std::fs::remove_file(&file);
                    return Err(error);
                }
                return Ok(file);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "troppi file"))
}

/// Evento per l'elenco dei download della barra: lo screenshot compare lì,
/// con "Apri" e "Mostra nella cartella" come un file scaricato.
pub fn event(path: &Path, png: &[u8]) -> String {
    // Larghezza e altezza dall'intestazione IHDR del PNG.
    let side = |at: usize| {
        png.get(at..at + 4)
            .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let key = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "downloadEvent({})",
        serde_json::json!({
            "run": "shot", "key": key, "name": name,
            "path": path.to_string_lossy(), "state": "done",
            "received": png.len(), "total": png.len(),
            "width": side(16), "height": side(20),
        })
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names() {
        assert_eq!(
            name("https://www.example.org/a?b#c", "2027-01-01 22.40.12"),
            "Screenshot example.org 2027-01-01 22.40.12.png"
        );
        assert_eq!(
            name("https://user@evil.test/../x", "../../2027<>"),
            "Screenshot evil.test ....2027.png"
        );
        assert_eq!(name("about:blank", ""), "Screenshot.png");
    }

    #[test]
    fn never_overwrites() {
        let temp = tempfile::tempdir().unwrap();
        let png = b"\x89PNG\r\n\x1a\nresto";
        let first = save(temp.path(), "Screenshot a.png", png).unwrap();
        let second = save(temp.path(), "Screenshot a.png", png).unwrap();
        assert_eq!(first.file_name().unwrap(), "Screenshot a.png");
        assert_eq!(second.file_name().unwrap(), "Screenshot a (1).png");
        assert_eq!(std::fs::read(&second).unwrap(), png);
        assert!(save(temp.path(), "x.png", b"GIF89a").is_err());
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        header.extend_from_slice(&[0, 0, 5, 250, 0, 0, 64, 0]);
        let text = event(&second, &header);
        assert!(text.contains(r#""width":1530"#) && text.contains(r#""height":16384"#));
    }
}
