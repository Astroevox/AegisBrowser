//! DNS cifrato (DNS-over-HTTPS) delle pagine.
//!
//! WebView2 ignora gli argomenti `--dns-over-https-mode` e `-templates` e la feature
//! `DnsOverHttps` (provato con il runtime 159). Legge invece la preferenza
//! `dns_over_https` nel suo file `Local State`, la stessa del pulsante di Edge. Il
//! file contiene anche la chiave che cifra i cookie: si modifica solo quella voce,
//! solo a motore spento e sostituendo il file in un colpo solo.
use crate::files::replace;
use serde_json::{Map, Value, json};
use std::{
    fs, io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use url::Url;

const FILE: &str = "dns";
const KEY: &str = "dns_over_https";
const MAX_URL: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doh {
    /// Mai cifrato: decide solo il DNS di sistema.
    Off,
    /// Comportamento originale del motore, con ritorno al DNS normale.
    Auto,
    Cloudflare,
    Quad9,
    Google,
    Custom(String),
}

/// Accetta un modello DoH (RFC 8484): HTTPS, senza credenziali né frammento e al
/// massimo con la variabile `{?dns}` in fondo.
fn template(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let (base, suffix) = match raw.strip_suffix("{?dns}") {
        Some(base) => (base, "{?dns}"),
        None => (raw, ""),
    };
    // Il motore separa più server con gli spazi: qui se ne accetta uno solo.
    if raw.len() > MAX_URL
        || !base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~:/?=&%[]".contains(&b))
    {
        return None;
    }
    let url = Url::parse(base).ok()?;
    let valid = url.scheme() == "https"
        // `url` accetterebbe «https:///percorso» prendendo il percorso per un sito.
        && base
            .split_at_checked(8)
            .is_some_and(|(s, rest)| s.eq_ignore_ascii_case("https://") && !rest.starts_with('/'))
        && url.host_str().is_some_and(|h| !h.is_empty())
        && url.username().is_empty()
        && url.password().is_none()
        && (suffix.is_empty() || url.query().is_none());
    valid.then(|| format!("{url}{suffix}"))
}

impl Doh {
    /// Un nome della lista oppure l'indirizzo di un server.
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw.trim() {
            "off" => Self::Off,
            "auto" => Self::Auto,
            "cloudflare" => Self::Cloudflare,
            "quad9" => Self::Quad9,
            "google" => Self::Google,
            other => Self::Custom(template(other)?),
        })
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Cloudflare => "cloudflare",
            Self::Quad9 => "quad9",
            Self::Google => "google",
            Self::Custom(url) => url,
        }
    }

    /// Con un server scelto la modalità è `secure`: se non risponde le pagine non si
    /// aprono, invece di tornare in silenzio al DNS in chiaro.
    fn preference(&self) -> Value {
        let (mode, templates) = match self {
            Self::Off => ("off", ""),
            Self::Auto => ("automatic", ""),
            Self::Cloudflare => ("secure", "https://cloudflare-dns.com/dns-query"),
            Self::Quad9 => ("secure", "https://dns.quad9.net/dns-query"),
            Self::Google => ("secure", "https://dns.google/dns-query{?dns}"),
            Self::Custom(url) => ("secure", url.as_str()),
        };
        json!({"mode": mode, "templates": templates})
    }
}

/// La scelta salvata. Un file illeggibile vale come nessuna scelta.
pub fn load(settings: &Path) -> Doh {
    fs::read_to_string(settings.join(FILE))
        .ok()
        .and_then(|raw| Doh::parse(&raw))
        .unwrap_or(Doh::Auto)
}

pub fn save(settings: &Path, doh: &Doh) -> io::Result<()> {
    replace(&settings.join(FILE), doh.text().as_bytes())
}

/// Le due cartelle dati WebView2 di un profilo: pagine normali e con estensioni.
fn engines(dir: &Path) -> [PathBuf; 2] {
    [
        dir.join("EBWebView"),
        dir.join("PagesWithExtensions").join("EBWebView"),
    ]
}

/// Il motore tiene `lockfile` aperto in esclusiva e lo cancella quando termina.
fn running(engine: &Path) -> bool {
    match fs::OpenOptions::new()
        .write(true)
        .share_mode(0)
        .open(engine.join("lockfile"))
    {
        Ok(_) => false,
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

/// Aspetta che i processi della sessione precedente siano usciti.
pub fn wait_stopped(dir: &Path, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while engines(dir).iter().any(|e| running(e)) {
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// `Ok(None)` se nel file c'è già la scelta giusta.
fn edited(path: &Path, doh: &Doh) -> io::Result<Option<String>> {
    let mut state = match fs::read(path) {
        // Se il contenuto non si capisce non si tocca: perderlo costa i cookie.
        Ok(raw) => serde_json::from_slice::<Map<String, Value>>(&raw)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(e),
    };
    let wanted = doh.preference();
    if state.get(KEY) == Some(&wanted) || (*doh == Doh::Auto && !state.contains_key(KEY)) {
        return Ok(None);
    }
    state.insert(KEY.into(), wanted);
    serde_json::to_string(&state).map(Some).map_err(Into::into)
}

/// Prepara il motore prima della prima vista. Va chiamata da una sola finestra.
pub fn apply(dir: &Path, doh: &Doh, limit: Duration) -> io::Result<()> {
    for engine in engines(dir) {
        let path = engine.join("Local State");
        if edited(&path, doh)?.is_none() {
            continue;
        }
        if !wait_stopped(dir, limit) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // Il motore può aver riscritto il file mentre usciva: si rilegge.
        if let Some(body) = edited(&path, doh)? {
            replace(&path, body.as_bytes())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_templates_are_accepted() {
        for good in [
            "https://dns.example.org/dns-query",
            "https://dns.example.org/dns-query{?dns}",
            "https://dns.example.org:8443/a%20b?x=1",
            "https://[2606:4700:4700::1111]/dns-query",
            "HTTPS://DNS.example.org/dns-query",
        ] {
            assert!(matches!(Doh::parse(good), Some(Doh::Custom(_))), "{good}");
        }
        for bad in [
            "",
            "secure",
            "http://dns.example.org/dns-query",
            "https:dns.example.org/dns-query",
            "https:///dns-query",
            "https://user@dns.example.org/",
            "https://dns.example.org/#x",
            "https://a.example/ https://b.example/",
            "https://a.example/\" --no-sandbox",
            "https://a.example/\nhttps://b.example/",
            "https://a.example/{dns}",
            "https://a.example/?x=1{?dns}",
            "https://è.example/",
        ] {
            assert_eq!(Doh::parse(bad), None, "{bad}");
        }
        assert_eq!(
            Doh::parse(&format!("https://a.example/{}", "a".repeat(300))),
            None
        );
    }

    #[test]
    fn choice_round_trip_and_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), Doh::Auto);
        for raw in [
            "off",
            "auto",
            "cloudflare",
            "quad9",
            "google",
            "https://a.example/q{?dns}",
        ] {
            let doh = Doh::parse(raw).unwrap();
            assert_eq!(doh.text(), raw);
            save(dir.path(), &doh).unwrap();
            assert_eq!(load(dir.path()), doh);
        }
        fs::write(dir.path().join(FILE), [0xff, 0xfe]).unwrap();
        assert_eq!(load(dir.path()), Doh::Auto);
    }

    #[test]
    fn engine_state_keeps_everything_else() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("EBWebView/Local State");
        let read = |p: &Path| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap();
        // Senza una scelta il motore resta com'è.
        apply(dir.path(), &Doh::Auto, Duration::ZERO).unwrap();
        assert!(!path.exists());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"os_crypt":{"encrypted_key":"RFBBUEk="},"n":13411111111111111}"#,
        )
        .unwrap();
        apply(dir.path(), &Doh::Quad9, Duration::ZERO).unwrap();
        let state = read(&path);
        assert_eq!(state["os_crypt"]["encrypted_key"], "RFBBUEk=");
        assert_eq!(state["n"], 13411111111111111u64);
        assert_eq!(state[KEY]["mode"], "secure");
        // Anche la cartella delle estensioni, che nasce più tardi.
        let other = dir.path().join("PagesWithExtensions/EBWebView/Local State");
        assert_eq!(
            read(&other)[KEY]["templates"],
            "https://dns.quad9.net/dns-query"
        );
        apply(dir.path(), &Doh::Off, Duration::ZERO).unwrap();
        assert_eq!(read(&path)[KEY], json!({"mode": "off", "templates": ""}));
    }

    #[test]
    fn damaged_or_busy_state_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let engine = dir.path().join("EBWebView");
        fs::create_dir_all(&engine).unwrap();
        let path = engine.join("Local State");
        fs::write(&path, "{troncato").unwrap();
        assert!(apply(dir.path(), &Doh::Google, Duration::ZERO).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{troncato");
        fs::write(&path, "{}").unwrap();
        let held = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(engine.join("lockfile"))
            .unwrap();
        let error = apply(dir.path(), &Doh::Google, Duration::from_millis(50)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        // Un file rimasto dopo un'interruzione di corrente non blocca nessuno.
        drop(held);
        apply(dir.path(), &Doh::Google, Duration::ZERO).unwrap();
    }
}
