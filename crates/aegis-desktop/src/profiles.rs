//! Profili separati (Lavoro, Personale…). Ognuno ha una cartella propria con cookie,
//! cronologia, preferiti, estensioni, password e sincronizzazione. Il profilo
//! predefinito resta nella posizione di sempre e non viene mai spostato.
use crate::files::replace;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const DEFAULT: &str = "default";
const FOLDER: &str = "Profiles";
const FILE: &str = "profiles.json";
const LOCK: &str = "profiles.lock";
const TRASH: &str = ".eliminato-";
const MAX: usize = 20;
const MAX_NAME: usize = 32;
const COLOR: &str = "#5b8def";
const SAVE: &str = "Impossibile salvare i profili. Controlla lo spazio disponibile.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// Finisce in un percorso: minuscole ASCII, cifre e trattini, mai un nome riservato.
pub fn valid_id(id: &str) -> bool {
    let reserved = matches!(id, "con" | "prn" | "aux" | "nul")
        || (id.len() == 4
            && (id.starts_with("com") || id.starts_with("lpt"))
            && id.as_bytes()[3].is_ascii_digit());
    (1..=MAX_NAME).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !reserved
}

/// Legge `--profile=<id>`. Un valore dubbio è un errore: aprire in silenzio il
/// profilo sbagliato mescolerebbe gli accessi.
pub fn from_args(args: &[String]) -> Result<String, String> {
    let mut found = args.iter().filter(|a| a.starts_with("--profile"));
    let Some(first) = found.next() else {
        return Ok(DEFAULT.into());
    };
    match first.strip_prefix("--profile=") {
        Some(id) if valid_id(id) && found.next().is_none() => Ok(id.to_owned()),
        _ => Err(
            "Profilo non valido. Usa --profile=<id> con lettere minuscole, cifre e trattini."
                .into(),
        ),
    }
}

/// Radice di un profilo: contiene `WebProfile` e i file dell'istanza.
pub fn base(root: &Path, id: &str) -> PathBuf {
    if id == DEFAULT {
        root.to_owned()
    } else {
        root.join(FOLDER).join(id)
    }
}

fn clean_name(raw: &str) -> Option<String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    // I controlli di direzione del testo potrebbero alterare il titolo della finestra.
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    ((1..=MAX_NAME).contains(&name.chars().count()) && !name.contains(odd)).then_some(name)
}

fn valid_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

fn default_profile() -> Profile {
    Profile {
        id: DEFAULT.into(),
        name: "Personale".into(),
        color: COLOR.into(),
    }
}

/// Il file si può modificare a mano: restano solo voci valide, il predefinito in testa.
fn checked(found: Vec<Profile>) -> Vec<Profile> {
    let mut list = vec![default_profile()];
    for mut item in found {
        let Some(name) = clean_name(&item.name).filter(|_| valid_id(&item.id)) else {
            continue;
        };
        item.name = name;
        if !valid_color(&item.color) {
            item.color = COLOR.into();
        }
        if item.id == DEFAULT {
            list[0] = item;
        } else if list.iter().all(|p| p.id != item.id) {
            list.push(item);
        }
    }
    list
}

/// Il predefinito c'è sempre. Se il file è rovinato si riparte dalle cartelle.
pub fn list(root: &Path) -> Vec<Profile> {
    match fs::read(root.join(FILE)) {
        Ok(raw) => match serde_json::from_slice(&raw) {
            Ok(found) => checked(found),
            Err(_) => folders(root),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => folders(root),
        Err(_) => checked(Vec::new()),
    }
}

fn folders(root: &Path) -> Vec<Profile> {
    let mut found: Vec<Profile> = fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .map(|id| Profile {
            name: id.clone(),
            id,
            color: COLOR.into(),
        })
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    checked(found)
}

pub fn find(root: &Path, id: &str) -> Option<Profile> {
    list(root).into_iter().find(|p| p.id == id)
}

/// Finestre di profili diversi possono modificare l'elenco nello stesso momento.
fn edit<T>(
    root: &Path,
    change: impl FnOnce(&mut Vec<Profile>) -> Result<T, String>,
) -> Result<T, String> {
    fs::create_dir_all(root).map_err(|_| SAVE)?;
    let end = Instant::now() + Duration::from_secs(5);
    let _held = loop {
        match fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(root.join(LOCK))
        {
            Ok(file) => break file,
            Err(e) if e.raw_os_error() == Some(32) && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return Err(SAVE.into()),
        }
    };
    // Un errore di lettura non deve far sparire i profili dall'elenco salvato.
    if let Err(e) = fs::read(root.join(FILE))
        && e.kind() != io::ErrorKind::NotFound
    {
        return Err(SAVE.into());
    }
    let mut items = list(root);
    let result = change(&mut items)?;
    let body = serde_json::to_vec_pretty(&items).map_err(|_| SAVE)?;
    replace(&root.join(FILE), &body).map_err(|_| SAVE)?;
    Ok(result)
}

fn check(items: &[Profile], id: &str, name: &str, color: &str) -> Result<String, String> {
    let name =
        clean_name(name).ok_or_else(|| format!("Scrivi un nome da 1 a {MAX_NAME} caratteri."))?;
    if !valid_color(color) {
        return Err("Colore non valido.".into());
    }
    let same = name.to_lowercase();
    if items
        .iter()
        .any(|p| p.id != id && p.name.to_lowercase() == same)
    {
        return Err("Esiste già un profilo con questo nome.".into());
    }
    Ok(name)
}

/// Un identificativo leggibile, utile nei collegamenti: «Lavoro» diventa `lavoro`.
fn slug(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        let c = match c {
            'à' | 'á' | 'â' | 'ä' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            c if c.is_ascii_lowercase() || c.is_ascii_digit() => c,
            _ => '-',
        };
        if out.len() < 24 && (c != '-' || !(out.is_empty() || out.ends_with('-'))) {
            out.push(c);
        }
    }
    let out = out.trim_end_matches('-');
    let stem = if valid_id(out) { out } else { "profilo" };
    std::iter::once(stem.to_owned())
        .chain((2..).map(|n| format!("{stem}-{n}")))
        .find(|id| id != DEFAULT && !taken(id))
        .unwrap_or_default()
}

pub fn create(root: &Path, name: &str, color: &str) -> Result<Profile, String> {
    edit(root, |items| {
        if items.len() >= MAX {
            return Err(format!("Puoi avere al massimo {MAX} profili."));
        }
        let name = check(items, "", name, color)?;
        let id = slug(&name, |id| {
            items.iter().any(|p| p.id == id) || base(root, id).exists()
        });
        fs::create_dir_all(base(root, &id)).map_err(|_| SAVE)?;
        let profile = Profile {
            id,
            name,
            color: color.to_lowercase(),
        };
        items.push(profile.clone());
        Ok(profile)
    })
}

pub fn update(root: &Path, id: &str, name: &str, color: &str) -> Result<(), String> {
    edit(root, |items| {
        let name = check(items, id, name, color)?;
        let item = items
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("Questo profilo non esiste più.")?;
        item.name = name;
        item.color = color.to_lowercase();
        Ok(())
    })
}

/// Rinominare la cartella riesce solo se nessun processo la usa: così un profilo
/// aperto non viene mai cancellato a metà. I file spariscono subito dopo.
pub fn delete(root: &Path, id: &str) -> Result<(), String> {
    if id == DEFAULT || !valid_id(id) {
        return Err("Il profilo predefinito non si può eliminare.".into());
    }
    edit(root, |items| {
        let index = items
            .iter()
            .position(|p| p.id == id)
            .ok_or("Questo profilo non esiste più.")?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let trash = root.join(FOLDER).join(format!("{TRASH}{id}-{stamp}"));
        match fs::rename(base(root, id), trash) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(format!(
                    "Chiudi le finestre del profilo «{}», aspetta qualche secondo e riprova.",
                    items[index].name
                ));
            }
            _ => {}
        }
        items.remove(index);
        Ok(())
    })?;
    sweep(root);
    Ok(())
}

/// Completa le eliminazioni interrotte.
pub fn sweep(root: &Path) {
    for entry in fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
    {
        if entry.file_name().to_string_lossy().starts_with(TRASH) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn profile_argument_is_strict() {
        assert_eq!(
            from_args(&args(&["https://example.org/"])).unwrap(),
            DEFAULT
        );
        assert_eq!(
            from_args(&args(&["--window", "--profile=lavoro-2"])).unwrap(),
            "lavoro-2"
        );
        for bad in [
            &["--profile"][..],
            &["--profile="],
            &["--profile", "lavoro"],
            &["--profiles=lavoro"],
            &["--profile=Lavoro"],
            &["--profile=../WebProfile"],
            &["--profile=..\\x"],
            &["--profile=a/b"],
            &["--profile=c:"],
            &["--profile=a b"],
            &["--profile=è"],
            &["--profile=-a"],
            &["--profile=a-"],
            &["--profile=nul"],
            &["--profile=com1"],
            &["--profile=a", "--profile=b"],
        ] {
            assert!(from_args(&args(bad)).is_err(), "{bad:?}");
        }
        assert!(from_args(&args(&[&format!("--profile={}", "a".repeat(33))])).is_err());
    }

    #[test]
    fn default_profile_stays_where_it_was() {
        let root = Path::new("C:/dati");
        assert_eq!(base(root, DEFAULT), root);
        assert_eq!(base(root, "lavoro"), root.join("Profiles").join("lavoro"));
    }

    #[test]
    fn create_rename_and_delete() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        assert_eq!(list(root).len(), 1);
        let work = create(root, "  Lavoro   è qui ", "#AA0011").unwrap();
        assert_eq!(
            (work.id.as_str(), work.name.as_str()),
            ("lavoro-e-qui", "Lavoro è qui")
        );
        assert_eq!(work.color, "#aa0011");
        assert!(create(root, "LAVORO È QUI", COLOR).is_err());
        assert!(create(root, "", COLOR).is_err());
        assert!(create(root, "a\u{202e}b", COLOR).is_err());
        assert!(create(root, "Rosso", "red").is_err());
        assert!(create(root, &"a".repeat(33), COLOR).is_err());
        assert_eq!(create(root, "日本", COLOR).unwrap().id, "profilo");
        assert_eq!(create(root, "Default", COLOR).unwrap().id, "default-2");
        assert_eq!(create(root, "NUL", COLOR).unwrap().id, "profilo-2");
        update(root, DEFAULT, "Casa", "#00ff00").unwrap();
        update(root, &work.id, "Ufficio", COLOR).unwrap();
        assert_eq!(list(root)[0].name, "Casa");
        assert_eq!(find(root, &work.id).unwrap().name, "Ufficio");
        assert!(update(root, "manca", "X", COLOR).is_err());
        assert!(delete(root, DEFAULT).is_err());
        assert!(delete(root, "../WebProfile").is_err());
        delete(root, &work.id).unwrap();
        assert!(find(root, &work.id).is_none() && !base(root, &work.id).exists());
        assert!(delete(root, &work.id).is_err());
    }

    #[test]
    fn open_profile_is_not_deleted() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = create(root, "Lavoro", COLOR).unwrap().id;
        let file = base(root, &id).join("WebProfile");
        fs::create_dir_all(&file).unwrap();
        let held = fs::File::create(file.join("engine.lock")).unwrap();
        assert!(delete(root, &id).unwrap_err().contains("Lavoro"));
        assert!(find(root, &id).is_some() && file.join("engine.lock").exists());
        drop(held);
        delete(root, &id).unwrap();
        assert_eq!(fs::read_dir(root.join(FOLDER)).unwrap().count(), 0);
    }

    #[test]
    fn damaged_list_is_rebuilt_from_folders() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = create(root, "Lavoro", COLOR).unwrap().id;
        fs::write(root.join(FILE), "[{\"id\":").unwrap();
        assert!(find(root, &id).is_some());
        let odd = r##"[{"id":"../x","name":"X","color":"#000000"},{"id":"a","name":"A","color":"url(x)"},{"id":"a","name":"B","color":"#000000"}]"##;
        fs::write(root.join(FILE), odd).unwrap();
        let found = list(root);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[1].name.as_str(), found[1].color.as_str()),
            ("A", COLOR)
        );
    }

    #[test]
    fn simultaneous_changes_are_all_kept() {
        let temp = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for i in 0..12 {
                let root = temp.path();
                scope.spawn(move || create(root, &format!("Profilo {i}"), COLOR).unwrap());
            }
        });
        assert_eq!(list(temp.path()).len(), 13);
        for i in 0..MAX {
            let _ = create(temp.path(), &format!("Altro {i}"), COLOR);
        }
        assert_eq!(list(temp.path()).len(), MAX);
    }
}
