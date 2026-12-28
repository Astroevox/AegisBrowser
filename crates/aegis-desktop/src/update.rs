//! Solo la release ufficiale può fornire un eseguibile. Gli indirizzi personalizzati
//! in AEGIS_UPDATE_URL e update-url.txt restano fonti di avvisi e link manuali.
use crate::Msg;
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    time::Duration,
};
use tao::event_loop::{ControlFlow, EventLoopProxy};

#[path = "update_install.rs"]
mod install;

const RELEASES: &str = "https://api.github.com/repos/astroplanet04/AegisBrowser/releases/latest";
#[cfg(windows)]
const ASSET: &str = "AegisBrowser-Setup.exe";
#[cfg(target_os = "linux")]
const ASSET: &str = "AegisBrowser-linux-amd64.deb";
#[cfg(target_os = "macos")]
const ASSET: &str = "AegisBrowser-macos.dmg";
const MAX_SIZE: u64 = 256 * 1024 * 1024;
const NETWORK: &str = "Download non riuscito. Controlla la connessione e riprova.";
const INVALID: &str = "Il pacchetto non corrisponde alla release. Installazione annullata.";
const STORAGE: &str = "Impossibile salvare il pacchetto. Controlla lo spazio disponibile.";

#[derive(Clone)]
pub(crate) struct Package {
    version: String,
    url: String,
    size: u64,
    sha256: String,
}

impl Package {
    fn copy_verified(
        &self,
        mut source: impl Read,
        mut file: impl Write,
        mut progress: impl FnMut(u8),
    ) -> Result<(), &'static str> {
        let mut hash = Sha256::new();
        let mut buffer = [0; 64 * 1024];
        let (mut received, mut last) = (0u64, 0);
        loop {
            let n = source.read(&mut buffer).map_err(|_| NETWORK)?;
            if n == 0 {
                break;
            }
            received += n as u64;
            if received > self.size {
                return Err(INVALID);
            }
            file.write_all(&buffer[..n]).map_err(|_| STORAGE)?;
            hash.update(&buffer[..n]);
            let percent = (received * 100 / self.size) as u8;
            if percent > last && percent < 100 {
                progress(percent);
                last = percent;
            }
        }
        if received != self.size || format!("{:x}", hash.finalize()) != self.sha256 {
            return Err(INVALID);
        }
        progress(100);
        Ok(())
    }

    fn download(
        &self,
        file: &mut std::fs::File,
        progress: impl FnMut(u8),
    ) -> Result<(), &'static str> {
        let client = Client::builder()
            .user_agent("AegisBrowser")
            .https_only(true)
            .connect_timeout(Duration::from_secs(12))
            .timeout(Duration::from_secs(300))
            .redirect(Policy::custom(|attempt| {
                let url = attempt.url();
                if attempt.previous().len() < 5
                    && url.scheme() == "https"
                    && url.port().is_none()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && matches!(
                        url.host_str(),
                        Some(
                            "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                                | "github-releases.githubusercontent.com"
                        )
                    )
                {
                    attempt.follow()
                } else {
                    attempt.error("Reindirizzamento non autorizzato")
                }
            }))
            .build()
            .map_err(|_| NETWORK)?;
        let response = client.get(&self.url).send().map_err(|_| NETWORK)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(NETWORK);
        }
        if response.content_length().is_some_and(|n| n != self.size) {
            return Err(INVALID);
        }
        self.copy_verified(response, &mut *file, progress)?;
        file.sync_all().map_err(|_| STORAGE)
    }
}

fn package(data: &Value, tag: &str) -> Option<Package> {
    if data["tag_name"] != tag || data["draft"] != false || data["prerelease"] != false {
        return None;
    }
    let [a, b, c] = version(tag)?;
    if tag != format!("v{a}.{b}.{c}") {
        return None;
    }
    let url =
        format!("https://github.com/astroplanet04/AegisBrowser/releases/download/{tag}/{ASSET}");
    let asset = data["assets"].as_array()?.iter().find(|asset| {
        asset["name"] == ASSET
            && asset["state"] == "uploaded"
            && asset["browser_download_url"] == url
    })?;
    let size = asset["size"].as_u64()?;
    let hash = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    if !(1..=MAX_SIZE).contains(&size)
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    Some(Package {
        version: tag.to_owned(),
        url,
        size,
        sha256: hash.to_ascii_lowercase(),
    })
}

fn endpoint() -> Option<String> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::read_to_string(exe.with_file_name("update-url.txt")).ok());
    beside
        .or_else(|| {
            Some(
                option_env!("AEGIS_UPDATE_URL")
                    .unwrap_or(RELEASES)
                    .to_owned(),
            )
        })
        .map(|s| s.trim().to_owned())
        .filter(|s| crate::allowed(s))
}

fn version(raw: &str) -> Option<[u32; 3]> {
    let mut parts = raw.trim().trim_start_matches(['v', 'V']).split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Accetta `{"version","url"}` oppure la risposta delle release di GitHub.
fn newer(data: &Value, current: &str) -> Option<Option<(String, String)>> {
    let found = data["version"].as_str().or(data["tag_name"].as_str())?;
    let url = data["url"].as_str();
    let url = data["html_url"]
        .as_str()
        .or(url)
        .filter(|s| crate::allowed(s))?;
    Some((version(found)? > version(current)?).then(|| (found.to_owned(), url.to_owned())))
}

fn fetch(url: &str) -> Option<String> {
    let client = Client::builder()
        .https_only(true)
        .redirect(if url == RELEASES {
            Policy::none()
        } else {
            Policy::limited(4)
        })
        .timeout(Duration::from_secs(10))
        .user_agent("AegisBrowser")
        .build()
        .ok()?;
    let response = client.get(url).send().ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    let mut body = String::new();
    response.take(256 * 1024).read_to_string(&mut body).ok()?;
    Some(body)
}

fn check() -> (Value, Option<Package>) {
    let Some(address) = endpoint() else {
        return (json!({"state": "off"}), None);
    };
    let Some(body) = fetch(&address) else {
        return (json!({"state":"error"}), None);
    };
    offer(&address, &body, env!("CARGO_PKG_VERSION"))
}

fn offer(address: &str, body: &str, current: &str) -> (Value, Option<Package>) {
    let error = || (json!({"state":"error"}), None);
    let Ok(data) = serde_json::from_str::<Value>(body) else {
        return error();
    };
    match newer(&data, current) {
        Some(Some((version, url))) if address != RELEASES => (
            json!({"state":"manual", "version":version, "url":url}),
            None,
        ),
        Some(Some((version, _))) => {
            let Some(asset) = package(&data, &version) else {
                return error();
            };
            (json!({"state":"new", "version":version}), Some(asset))
        }
        Some(None) => (json!({"state":"current"}), None),
        None => error(),
    }
}

pub(crate) enum Event {
    Checked(Value, Option<Package>),
    Progress(u8),
    Installing,
    Finished(Result<(), &'static str>),
}

#[derive(Default)]
pub(crate) struct Updater {
    on_start: bool,
    #[cfg(windows)]
    window: Option<std::fs::File>,
    offer: Option<Package>,
    // Durante il controllo ricordiamo se l'utente ne ha richiesto il risultato.
    checking: Option<bool>,
    installing: bool,
}

impl Updater {
    pub fn new(on_start: bool) -> std::io::Result<Self> {
        Ok(Self {
            on_start,
            #[cfg(windows)]
            window: install::register_window()?,
            ..Self::default()
        })
    }

    fn request_check(&mut self, asked: bool) -> bool {
        if self.installing || (!asked && !self.on_start) {
            return false;
        }
        if let Some(notify) = &mut self.checking {
            *notify |= asked;
            return false;
        }
        self.on_start = false;
        self.checking = Some(asked);
        true
    }

    pub fn check(&mut self, proxy: &EventLoopProxy<Msg>, asked: bool) {
        if !self.request_check(asked) {
            return;
        }
        let reply = proxy.clone();
        std::thread::spawn(move || {
            #[cfg(windows)]
            if !asked {
                install::cleanup();
            }
            let (result, offer) = check();
            let _ = reply.send_event(Msg::Update(Event::Checked(result, offer)));
        });
    }

    // Dalla barra si accetta solo la versione già proposta, mai un URL o un percorso.
    fn begin(&mut self, version: &str) -> Option<Package> {
        if self.checking.is_some() || self.installing {
            return None;
        }
        let package = self.offer.as_ref().filter(|p| p.version == version)?;
        self.installing = true;
        Some(package.clone())
    }

    pub fn install(&mut self, proxy: &EventLoopProxy<Msg>, version: &str) {
        if self.installing {
            return;
        }
        let Some(asset) = self.begin(version) else {
            let _ = proxy.send_event(Msg::Update(Event::Finished(Err(
                "Controlla di nuovo gli aggiornamenti nelle impostazioni.",
            ))));
            return;
        };
        #[cfg(windows)]
        {
            // Mantieni l'esclusiva fino all'uscita, anche dopo l'avvio del setup.
            drop(self.window.take());
            match install::exclusive() {
                Ok(lock) => self.window = Some(lock),
                Err(error) => {
                    let _ = proxy.send_event(Msg::Update(Event::Finished(Err(error))));
                    return;
                }
            }
        }
        let reply = proxy.clone();
        std::thread::spawn(move || {
            let send = |event| {
                let _ = reply.send_event(Msg::Update(event));
            };
            let result = install::apply(&asset, send);
            send(Event::Finished(result));
        });
    }

    pub fn handle(&mut self, event: Event, flow: &mut ControlFlow) -> String {
        match event {
            Event::Checked(result, offer) => {
                let asked = self.checking.take().unwrap_or(false);
                self.offer = offer;
                format!("updateResult({result},{asked})")
            }
            Event::Progress(percent) => format!("updateProgress('downloading',{percent})"),
            Event::Installing => "updateProgress('installing')".into(),
            Event::Finished(Err(message)) => {
                #[cfg(windows)]
                if self.installing {
                    drop(self.window.take());
                    self.window = install::register_window().ok().flatten();
                }
                self.installing = false;
                format!("updateProgress('error',null,{})", json!(message))
            }
            Event::Finished(Ok(())) => {
                *flow = ControlFlow::Exit;
                String::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_endpoint_is_valid() {
        assert!(crate::allowed(RELEASES));
    }

    #[test]
    fn manual_check_during_startup_also_gets_the_result() {
        let mut state = Updater {
            on_start: true,
            ..Updater::default()
        };
        assert!(state.request_check(false));
        assert!(!state.request_check(true));
        let mut flow = ControlFlow::Wait;
        let reply = state.handle(Event::Checked(json!({"state":"current"}), None), &mut flow);
        assert_eq!(reply, r#"updateResult({"state":"current"},true)"#);
        assert!(!state.request_check(false));
        assert!(state.request_check(true));
    }

    #[test]
    #[ignore = "scarica la release pubblica senza eseguirla"]
    fn public_download() {
        let body = fetch(RELEASES).unwrap();
        let (notice, package) = offer(RELEASES, &body, "0.0.0");
        assert_eq!(notice["state"], "new");
        let mut updater = Updater::default();
        let mut flow = ControlFlow::Wait;
        updater.handle(Event::Checked(notice.clone(), package), &mut flow);
        let asset = updater.begin(notice["version"].as_str().unwrap()).unwrap();
        let mut file = tempfile::tempfile().unwrap();
        asset.download(&mut file, |_| {}).unwrap();
        assert_eq!(file.metadata().unwrap().len(), asset.size);
        assert_eq!(flow, ControlFlow::Wait);
        assert_eq!(
            offer("https://example.org/", &body, "0.0.0").0["state"],
            "manual"
        );
        assert!(offer("https://example.org/", &body, "0.0.0").1.is_none());
    }

    #[test]
    fn consent_is_bound_to_the_offer_and_not_reusable_in_flight() {
        let mut state = Updater::default();
        assert!(state.begin("v1.0.0").is_none());
        state.offer = Some(Package {
            version: "v1.0.0".into(),
            url: String::new(),
            size: 3,
            sha256: String::new(),
        });
        assert!(state.begin("https://example.org/app.exe").is_none());
        assert!(state.begin("v1.0.1").is_none());
        assert!(state.begin("v1.0.0").is_some());
        assert!(state.begin("v1.0.0").is_none());
        let mut flow = ControlFlow::Wait;
        state.handle(Event::Finished(Err(NETWORK)), &mut flow);
        assert_eq!(flow, ControlFlow::Wait);
        assert!(state.begin("v1.0.0").is_some());
        state.handle(Event::Finished(Ok(())), &mut flow);
        assert_eq!(flow, ControlFlow::Exit);
    }

    #[test]
    fn only_a_complete_verified_download_reaches_the_installer() {
        let package = Package {
            version: "v1.0.0".into(),
            url: String::new(),
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        for bytes in ["ab", "abd", "abcd"] {
            let mut file = Vec::new();
            assert!(
                package
                    .copy_verified(bytes.as_bytes(), &mut file, |_| {})
                    .is_err()
            );
        }
        let mut file = Vec::new();
        let mut progress = Vec::new();
        package
            .copy_verified(&b"abc"[..], &mut file, |p| progress.push(p))
            .unwrap();
        assert_eq!(file, b"abc");
        assert_eq!(progress.last(), Some(&100));
    }

    #[test]
    fn only_a_matching_official_release_can_be_installed() {
        let url = format!(
            "https://github.com/astroplanet04/AegisBrowser/releases/download/v1.0.0/{ASSET}"
        );
        let data = serde_json::json!({
            "tag_name":"v1.0.0", "draft":false, "prerelease":false,
            "assets":[{"name":ASSET,"browser_download_url":url,"size":3,
                "digest":format!("sha256:{}", "ab".repeat(32)), "state":"uploaded"}]
        });
        assert!(package(&data, "v1.0.0").is_some());
        assert!(package(&data, "v1.0.1").is_none());
        for (field, invalid) in [
            ("digest", serde_json::json!(null)),
            ("size", serde_json::json!(0)),
            ("name", serde_json::json!("altro.exe")),
            (
                "browser_download_url",
                serde_json::json!("https://example.org/a"),
            ),
        ] {
            let mut bad = data.clone();
            bad["assets"][0][field] = invalid;
            assert!(package(&bad, "v1.0.0").is_none());
        }
    }

    #[test]
    fn compares_versions_from_both_formats() {
        let own = r#"{"version":"0.16.0","url":"https://example.org/a"}"#;
        let feed = "https://example.org/feed";
        assert_eq!(offer(feed, own, "0.15.0").0["state"], "manual");
        assert_eq!(offer(feed, own, "0.16.0").0["state"], "current");
        assert_eq!(offer(RELEASES, own, "0.15.0").0["state"], "error");
        let github = r#"{"tag_name":"v1.0.0","html_url":"https://example.org/r","url":"https://api.example.org/"}"#;
        assert_eq!(
            offer(feed, github, "0.15.0").0["url"],
            "https://example.org/r"
        );
        assert_eq!(
            offer(feed, r#"{"version":"9.0.0","url":"file:///x"}"#, "0.1.0").0["state"],
            "error"
        );
        assert_eq!(offer(feed, "no", "0.1.0").0["state"], "error");
    }
}
