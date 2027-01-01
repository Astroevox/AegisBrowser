//! Liste di blocco: scaricamento, lista interna e scelta dell'utente.
//!
//! Parte comune a Windows (motore `adblock`) e a WebKit (content blocker).
//! EasyList ed EasyPrivacy sono scritte dagli autori di EasyList
//! (<https://easylist.to/>) e distribuite con doppia licenza GPLv3 oppure
//! CC BY-SA 3.0. Non sono incluse nel programma: si scaricano nel profilo.
use std::{
    collections::HashSet,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Nome del file nel profilo e indirizzo di origine.
pub const SOURCES: [(&str, &str); 2] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    (
        "easyprivacy.txt",
        "https://easylist.to/easylist/easyprivacy.txt",
    ),
];
const MAX_LIST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub fn folder(profile: &Path) -> PathBuf {
    profile.join("lists")
}

/// Dominio registrabile: `a.example.co.uk` diventa `example.co.uk`.
pub fn site(host: &str) -> &str {
    psl::domain_str(host).unwrap_or(host)
}

/// Stato scelto dalla barra: `{"on": bool, "off": ["sito", …], "lists"?: bool}`.
#[derive(Default)]
pub struct Choice {
    pub off: bool,
    pub lists_off: bool,
    pub allowed_sites: HashSet<String>,
}

impl Choice {
    pub fn parse(raw: &str) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Raw {
            on: bool,
            off: Vec<String>,
            lists: Option<bool>,
        }
        let raw: Raw = serde_json::from_str(raw).ok()?;
        Some(Self {
            off: !raw.on,
            lists_off: !raw.lists.unwrap_or(true),
            allowed_sites: raw.off.iter().map(|h| site(h).to_owned()).collect(),
        })
    }
}

/// Impostazioni per sito scelte dalla barra: `{"js": [host, …], "images": [host, …]}`
/// elenca i siti dove JavaScript o le immagini sono spenti. Vale anche per i sottodomini.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct SitePrefs {
    pub no_js: HashSet<String>,
    pub no_images: HashSet<String>,
}

impl SitePrefs {
    pub fn parse(raw: &str) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Raw {
            #[serde(default)]
            js: Vec<String>,
            #[serde(default)]
            images: Vec<String>,
        }
        let raw: Raw = serde_json::from_str(raw).ok()?;
        let hosts = |list: Vec<String>| {
            list.into_iter()
                .take(500)
                .map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase())
                .filter(|h| {
                    !h.is_empty()
                        && h.len() <= 253
                        && h.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                })
                .collect()
        };
        Some(Self {
            no_js: hosts(raw.js),
            no_images: hosts(raw.images),
        })
    }

    /// Vero se `host`, o un suo dominio superiore, è nell'elenco.
    pub fn listed(list: &HashSet<String>, host: &str) -> bool {
        if list.is_empty() {
            return false;
        }
        let mut name = host.trim_end_matches('.');
        loop {
            if list.contains(name) {
                return true;
            }
            match name.split_once('.') {
                Some((_, rest)) if rest.contains('.') => name = rest,
                _ => return false,
            }
        }
    }

    pub fn script_allowed(&self, host: &str) -> bool {
        !Self::listed(&self.no_js, host)
    }

    /// Solo su Windows: con WebKit le immagini si bloccano con le regole del motore.
    #[allow(dead_code)]
    pub fn images_allowed(&self, host: &str) -> bool {
        !Self::listed(&self.no_images, host)
    }
}

/// Lista interna più quella facoltativa dell'utente, `blocklist.txt` nel profilo.
pub fn domains(profile: &Path) -> HashSet<String> {
    let mut domains: HashSet<String> = parse(include_str!("blocklist.txt")).collect();
    if let Ok(own) = std::fs::read_to_string(profile.join("blocklist.txt")) {
        domains.extend(parse(&own));
    }
    domains
}

fn parse(list: &str) -> impl Iterator<Item = String> + '_ {
    list.lines()
        .map(|line| line.split('#').next().unwrap_or_default())
        // Accetta anche il formato hosts: "0.0.0.0 dominio".
        .filter_map(|line| line.split_whitespace().last())
        .filter(|name| name.contains('.'))
        .map(str::to_ascii_lowercase)
}

/// Testo delle liste salvate nel profilo; quelle mancanti non contano.
pub fn texts(profile: &Path) -> Vec<String> {
    let folder = folder(profile);
    SOURCES
        .iter()
        .filter_map(|(name, _)| std::fs::read_to_string(folder.join(name)).ok())
        .collect()
}

/// Scarica le liste vecchie o mancanti, finché `stop` non chiede di smettere.
/// Blocca il chiamante: va eseguita in un thread a parte.
pub fn refresh(profile: &Path, stop: impl Fn() -> bool) {
    for (name, url) in SOURCES {
        // Ricontrollato a ogni giro: la scelta può cambiare durante il download.
        if stop() {
            break;
        }
        let file = folder(profile).join(name);
        if stale(&file)
            && let Some(body) = download(url)
        {
            let _ = save(&file, &body);
        }
    }
}

/// Vero se il file manca o ha più di 7 giorni.
fn stale(file: &Path) -> bool {
    std::fs::metadata(file)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| SystemTime::now().duration_since(time).ok())
        .is_none_or(|age| age > MAX_AGE)
}

fn download(url: &str) -> Option<Vec<u8>> {
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(60))
        .user_agent("AegisBrowser")
        .build()
        .ok()?;
    let response = client.get(url).send().ok()?.error_for_status().ok()?;
    let mut body = Vec::new();
    response
        .take(MAX_LIST_BYTES + 1)
        .read_to_end(&mut body)
        .ok()?;
    // Scarta i file troppo grandi e le pagine che non sono una lista.
    (body.len() as u64 <= MAX_LIST_BYTES && body.starts_with(b"[Adblock")).then_some(body)
}

/// Scrittura atomica: file temporaneo nella stessa cartella, poi rinomina.
pub fn save(file: &Path, body: &[u8]) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    temp.write_all(body)?;
    temp.as_file().sync_all()?;
    temp.persist(file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_and_freshness() {
        let choice = Choice::parse(r#"{"on":true,"off":["www.example.co.uk"]}"#).unwrap();
        assert!(!choice.off && !choice.lists_off);
        assert!(choice.allowed_sites.contains("example.co.uk"));
        assert!(Choice::parse("{}").is_none());
        let temp = tempfile::tempdir().unwrap();
        let file = folder(temp.path()).join("easylist.txt");
        assert!(stale(&file));
        save(&file, b"[Adblock]\n").unwrap();
        assert!(!stale(&file));
        // Con le liste spente non si scarica nulla: il file mancante resta mancante.
        refresh(temp.path(), || true);
        assert_eq!(texts(temp.path()).len(), 1);
    }

    #[test]
    fn site_prefs_cover_subdomains_only() {
        let prefs =
            SitePrefs::parse(r#"{"js":["Example.com."," bad host","x/y"],"images":["img.test"]}"#)
                .unwrap();
        assert_eq!(prefs.no_js.len(), 1);
        assert!(!prefs.script_allowed("example.com"));
        assert!(!prefs.script_allowed("www.example.com"));
        assert!(!prefs.script_allowed("a.b.example.com"));
        assert!(prefs.script_allowed("notexample.com"));
        assert!(prefs.script_allowed("com"));
        assert!(!prefs.images_allowed("img.test"));
        assert!(prefs.images_allowed("example.com"));
        assert_eq!(SitePrefs::parse("{}"), Some(SitePrefs::default()));
        assert!(SitePrefs::parse("[").is_none());
    }

    #[test]
    fn reads_the_hosts_format() {
        let found: Vec<_> = parse("0.0.0.0 ADS.test # mio\n# nota\nlocalhost\nx.test\n").collect();
        assert_eq!(found, ["ads.test", "x.test"]);
    }
}
