//! Liste di blocco: scaricamento, lista interna e scelta dell'utente.
//!
//! Parte comune a Windows (motore `adblock`) e a WebKit (content blocker).
//! EasyList ed EasyPrivacy sono scritte dagli autori di EasyList
//! (<https://easylist.to/>) e distribuite con doppia licenza GPLv3 oppure
//! CC BY-SA 3.0. La EasyList Cookie List, per i banner dei cookie, è di Fanboy
//! (<https://secure.fanboy.co.nz/>) con licenza CC BY 3.0. Non sono incluse nel
//! programma: si scaricano nel profilo.
use std::{
    collections::HashSet,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Nome del file nel profilo e indirizzo di origine.
pub const SOURCES: [(&str, &str); 3] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    (
        "easyprivacy.txt",
        "https://easylist.to/easylist/easyprivacy.txt",
    ),
    (
        COOKIES,
        "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
    ),
];
/// Lista dei banner dei cookie: si usa solo se la scelta è attiva.
pub const COOKIES: &str = "cookies.txt";
/// File che spegne la lista dei cookie. Sta nel profilo perché il motore si
/// prepara all'avvio, prima che la barra invii le sue scelte.
const NO_COOKIES: &str = "no-cookies";
const MAX_LIST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub fn folder(profile: &Path) -> PathBuf {
    profile.join("lists")
}

/// Vero se i banner dei cookie vanno nascosti (la scelta predefinita).
pub fn cookies_on(profile: &Path) -> bool {
    !folder(profile).join(NO_COOKIES).exists()
}

/// Salva la scelta sui banner dei cookie; vero se è cambiata.
pub fn set_cookies(profile: &Path, on: bool) -> bool {
    if cookies_on(profile) == on {
        return false;
    }
    let marker = folder(profile).join(NO_COOKIES);
    if on {
        let _ = std::fs::remove_file(marker);
    } else {
        let _ = std::fs::create_dir_all(folder(profile));
        let _ = std::fs::write(marker, b"");
    }
    true
}

/// Le liste in uso: quella dei cookie solo se è attiva.
pub fn sources(profile: &Path) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    let cookies = cookies_on(profile);
    SOURCES
        .iter()
        .filter(move |(name, _)| cookies || *name != COOKIES)
}

/// Dominio registrabile: `a.example.co.uk` diventa `example.co.uk`.
pub fn site(host: &str) -> &str {
    psl::domain_str(host).unwrap_or(host)
}

/// Stato scelto dalla barra: `{"on": bool, "off": ["sito", …], "lists"?: bool, "cookies"?: bool}`.
#[derive(Default)]
pub struct Choice {
    pub off: bool,
    pub lists_off: bool,
    pub allowed_sites: HashSet<String>,
    /// Banner dei cookie nascosti; `None` se la barra non lo dice.
    pub cookies: Option<bool>,
}

impl Choice {
    pub fn parse(raw: &str) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Raw {
            on: bool,
            off: Vec<String>,
            lists: Option<bool>,
            cookies: Option<bool>,
        }
        let raw: Raw = serde_json::from_str(raw).ok()?;
        Some(Self {
            off: !raw.on,
            lists_off: !raw.lists.unwrap_or(true),
            allowed_sites: raw.off.iter().map(|h| site(h).to_owned()).collect(),
            cookies: raw.cookies,
        })
    }
}

/// Impostazioni per sito scelte dalla barra: `{"js": [host, …], "images": [host, …],
/// "fp": [host, …], "fingerprint": bool}` elenca i siti dove JavaScript, immagini o
/// protezione dall'impronta sono spenti. Vale anche per i sottodomini.
#[derive(Debug, PartialEq, Eq)]
pub struct SitePrefs {
    pub no_js: HashSet<String>,
    pub no_images: HashSet<String>,
    pub no_fingerprint: HashSet<String>,
    /// Protezione dall'impronta attiva in generale.
    pub fingerprint: bool,
}

impl Default for SitePrefs {
    fn default() -> Self {
        Self {
            no_js: HashSet::new(),
            no_images: HashSet::new(),
            no_fingerprint: HashSet::new(),
            fingerprint: true,
        }
    }
}

impl SitePrefs {
    pub fn parse(raw: &str) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Raw {
            #[serde(default)]
            js: Vec<String>,
            #[serde(default)]
            images: Vec<String>,
            #[serde(default)]
            fp: Vec<String>,
            fingerprint: Option<bool>,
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
            no_fingerprint: hosts(raw.fp),
            fingerprint: raw.fingerprint.unwrap_or(true),
        })
    }

    /// Script da eseguire all'inizio di ogni documento; vuoto se la protezione è spenta.
    /// `seed` cambia a ogni avvio: l'impronta non resta uguale tra una sessione e l'altra.
    pub fn document_script(&self, seed: u32) -> String {
        if !self.fingerprint {
            return String::new();
        }
        let mut exempt: Vec<_> = self.no_fingerprint.iter().collect();
        exempt.sort_unstable();
        include_str!("fingerprint.js")
            .replacen(
                "__EXEMPT__",
                &serde_json::to_string(&exempt).unwrap_or_default(),
                1,
            )
            .replacen("__SEED__", &seed.to_string(), 1)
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

/// Siti da cancellare dopo la chiusura della loro ultima scheda.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Clearing {
    /// Siti registrabili: i cookie si cancellano per dominio.
    pub sites: Vec<String>,
    /// Host visti in questa sessione per quei siti, con e senza `www.`.
    pub hosts: Vec<String>,
}

impl Clearing {
    /// `{"closed": [host], "open": [host], "keep": [host], "seen": [host]}` dalla barra.
    /// Un sito resta se uno dei suoi host è ancora aperto o fra le eccezioni.
    pub fn parse(raw: &str) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Raw {
            closed: Vec<String>,
            #[serde(default)]
            open: Vec<String>,
            #[serde(default)]
            keep: Vec<String>,
            #[serde(default)]
            seen: Vec<String>,
        }
        let raw: Raw = serde_json::from_str(raw).ok()?;
        let clean = |list: Vec<String>| -> Vec<String> {
            list.into_iter()
                .take(1000)
                .map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase())
                .filter(|h| {
                    h.contains('.')
                        && h.len() <= 253
                        && h.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                })
                .collect()
        };
        let busy: HashSet<String> = clean(raw.open)
            .into_iter()
            .chain(clean(raw.keep))
            .map(|h| site(&h).to_owned())
            .collect();
        let mut sites: Vec<String> = clean(raw.closed)
            .iter()
            .map(|h| site(h).to_owned())
            .filter(|s| !busy.contains(s))
            .collect();
        sites.sort_unstable();
        sites.dedup();
        let mut hosts: Vec<String> = clean(raw.seen)
            .into_iter()
            .filter(|h| sites.iter().any(|s| site(h) == s))
            .chain(sites.iter().cloned())
            .flat_map(|h| [format!("www.{}", h.trim_start_matches("www.")), h])
            .collect();
        hosts.sort_unstable();
        hosts.dedup();
        Some(Self { sites, hosts })
    }

    /// Vero se il dominio di un cookie o di un archivio appartiene a un sito da cancellare.
    pub fn covers(&self, domain: &str) -> bool {
        let domain = domain.trim_start_matches('.').trim_end_matches('.');
        self.sites
            .iter()
            .any(|s| site(&domain.to_ascii_lowercase()) == s)
    }
}

/// Numero diverso a ogni avvio, per il rumore della protezione dall'impronta.
pub fn session_seed() -> u32 {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    (now.subsec_nanos() ^ (now.as_secs() as u32)).wrapping_mul(2_654_435_761) ^ std::process::id()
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
    sources(profile)
        .filter_map(|(name, _)| std::fs::read_to_string(folder.join(name)).ok())
        .collect()
}

/// Scarica le liste vecchie o mancanti, finché `stop` non chiede di smettere.
/// Blocca il chiamante: va eseguita in un thread a parte.
pub fn refresh(profile: &Path, stop: impl Fn() -> bool) {
    for (name, url) in sources(profile) {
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
        // La lista dei cookie conta solo se la scelta è attiva.
        save(
            &folder(temp.path()).join(COOKIES),
            b"[Adblock]\n##.cookie\n",
        )
        .unwrap();
        assert!(cookies_on(temp.path()));
        assert_eq!(texts(temp.path()).len(), 2);
        assert!(set_cookies(temp.path(), false));
        assert!(!set_cookies(temp.path(), false));
        assert_eq!(texts(temp.path()).len(), 1);
        assert!(set_cookies(temp.path(), true));
        assert_eq!(texts(temp.path()).len(), 2);
        let choice = Choice::parse(r#"{"on":true,"off":[],"cookies":false}"#).unwrap();
        assert_eq!(choice.cookies, Some(false));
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
        let script = SitePrefs::parse(r#"{"fp":["b.test","a.test"]}"#)
            .unwrap()
            .document_script(7);
        assert!(script.contains(r#"const exempt = ["a.test","b.test"]"#));
        assert!(script.contains("let seed = 7 >>> 0"));
        assert!(!script.contains("__"));
        let off = SitePrefs::parse(r#"{"fingerprint":false}"#).unwrap();
        assert!(off.document_script(7).is_empty());
        assert!(SitePrefs::parse("[").is_none());
    }

    #[test]
    fn clears_only_sites_without_open_tabs() {
        let clearing = Clearing::parse(
            r#"{"closed":["mail.example.com","news.test","kept.org","bad host"],
                "open":["www.example.com"],"keep":["kept.org"],
                "seen":["a.news.test","other.test"]}"#,
        )
        .unwrap();
        assert_eq!(clearing.sites, ["news.test"]);
        assert_eq!(
            clearing.hosts,
            [
                "a.news.test",
                "news.test",
                "www.a.news.test",
                "www.news.test"
            ]
        );
        assert!(clearing.covers(".news.test"));
        assert!(clearing.covers("a.news.test"));
        assert!(!clearing.covers("example.com"));
        assert!(Clearing::parse("{}").is_none());
    }

    #[test]
    fn reads_the_hosts_format() {
        let found: Vec<_> = parse("0.0.0.0 ADS.test # mio\n# nota\nlocalhost\nx.test\n").collect();
        assert_eq!(found, ["ads.test", "x.test"]);
    }
}
