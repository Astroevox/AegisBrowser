//! Solo la release ufficiale può fornire un eseguibile. Gli indirizzi personalizzati
//! in AEGIS_UPDATE_URL e update-url.txt restano fonti di avvisi e link manuali.
use crate::Msg;
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{StatusCode, blocking::Client, redirect::Policy};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    time::Duration,
};
use tao::event_loop::{ControlFlow, EventLoopProxy};

#[path = "update_install.rs"]
mod install;

// Il proprietario è cambiato da astroplanet04 ad Astroevox: GitHub reindirizza
// i vecchi indirizzi, ma qui si usa quello attuale.
const RELEASES: &str = "https://api.github.com/repos/Astroevox/AegisBrowser/releases/latest";
#[cfg(windows)]
const ASSET: &str = "AegisBrowser-Setup.exe";
#[cfg(target_os = "linux")]
const DEB: &str = "AegisBrowser-linux-amd64.deb";
#[cfg(target_os = "linux")]
const APPIMAGE: &str = "AegisBrowser-linux-x86_64.AppImage";
#[cfg(target_os = "macos")]
const ASSET: &str = "AegisBrowser-macos.dmg";

/// Pacchetto della release adatto a questa installazione. Su Linux lo stesso
/// programma arriva come .deb oppure come AppImage.
fn asset() -> &'static str {
    #[cfg(target_os = "linux")]
    return if install::appimage().is_some() {
        APPIMAGE
    } else {
        DEB
    };
    #[cfg(not(target_os = "linux"))]
    ASSET
}
const MAX_SIZE: u64 = 256 * 1024 * 1024;
/// Chiave pubblica Ed25519 delle release. La privata sta fuori dal repository e da
/// GitHub: chi controlla l'account non può firmare. Si usa con installer/sign.cjs.
const UPDATE_KEY: &str = "5rJ4aqIbuN9r355XP9qy1AKigTncWZchigQHtvO08Vo=";
/// Una firma è una riga base64 di 88 caratteri.
const MAX_SIGNATURE: u64 = 128;
const NETWORK: &str = "Download non riuscito. Controlla la connessione e riprova.";
const INVALID: &str = "Il pacchetto non corrisponde alla release. Installazione annullata.";
const UNSIGNED: &str = "Questa release non è firmata. Installazione annullata.";
const FORGED: &str = "La firma dell’aggiornamento non è valida. Installazione annullata.";
const STORAGE: &str = "Impossibile salvare il pacchetto. Controlla lo spazio disponibile.";

/// Nome e versione impediscono di riusare la firma di un altro pacchetto o di una
/// release precedente. Il formato deve coincidere con installer/sign.cjs.
fn signed_message(name: &str, version: &str, sha256: &str) -> String {
    let version = version.trim_start_matches('v');
    format!("aegis-update-v1\n{name}\n{version}\n{sha256}\n")
}

fn read_signature(status: StatusCode, body: impl Read) -> Result<String, &'static str> {
    match status {
        StatusCode::OK => {}
        StatusCode::NOT_FOUND => return Err(UNSIGNED),
        _ => return Err(NETWORK),
    }
    let mut raw = Vec::new();
    body.take(MAX_SIGNATURE + 1)
        .read_to_end(&mut raw)
        .map_err(|_| NETWORK)?;
    if raw.len() as u64 > MAX_SIGNATURE {
        return Err(FORGED);
    }
    String::from_utf8(raw).map_err(|_| FORGED)
}

fn verify_signature(
    key: &str,
    name: &str,
    version: &str,
    sha256: &str,
    signature: &str,
) -> Result<(), &'static str> {
    let key = STANDARD.decode(key).map_err(|_| FORGED)?;
    let signature = STANDARD.decode(signature.trim()).map_err(|_| FORGED)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(signed_message(name, version, sha256).as_bytes(), &signature)
        .map_err(|_| FORGED)
}

/// Segue solo i reindirizzamenti verso gli host dei file di GitHub.
fn asset_client() -> Result<Client, &'static str> {
    Client::builder()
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
        .map_err(|_| NETWORK)
}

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

    /// La firma copre lo SHA-256 atteso, che `copy_verified` confronta poi con i
    /// byte ricevuti: senza una firma valida il pacchetto non viene nemmeno scaricato.
    fn download(
        &self,
        file: &mut std::fs::File,
        progress: impl FnMut(u8),
    ) -> Result<(), &'static str> {
        let client = asset_client()?;
        let response = client
            .get(format!("{}.sig", self.url))
            .timeout(Duration::from_secs(20))
            .send()
            .map_err(|_| NETWORK)?;
        let signature = read_signature(response.status(), response)?;
        verify_signature(UPDATE_KEY, asset(), &self.version, &self.sha256, &signature)?;
        self.fetch_verified(&client, file, progress)
    }

    fn fetch_verified(
        &self,
        client: &Client,
        file: &mut std::fs::File,
        progress: impl FnMut(u8),
    ) -> Result<(), &'static str> {
        let response = client.get(&self.url).send().map_err(|_| NETWORK)?;
        if response.status() != StatusCode::OK {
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
    let name = asset();
    let asset = data["assets"].as_array()?.iter().find(|asset| {
        asset["name"] == name
            && asset["state"] == "uploaded"
            && asset["browser_download_url"]
                .as_str()
                .is_some_and(|url| official_url(url, tag, name))
    })?;
    let url = asset["browser_download_url"].as_str()?.to_owned();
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

/// File di una release di AegisBrowser su GitHub. Il proprietario può cambiare
/// nome (è già successo): conta il percorso, il pacchetto resta firmato.
fn official_url(url: &str, tag: &str, name: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://github.com/") else {
        return false;
    };
    let Some((owner, path)) = rest.split_once('/') else {
        return false;
    };
    (1..=39).contains(&owner.len())
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && path == format!("AegisBrowser/releases/download/{tag}/{name}")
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
        .redirect(if url.starts_with("https://api.github.com/") {
            // Dopo un cambio di nome GitHub risponde 301 verso
            // /repositories/<id>: si segue solo dentro api.github.com.
            Policy::custom(|attempt| {
                let next = attempt.url();
                if attempt.previous().len() < 3
                    && next.scheme() == "https"
                    && next.host_str() == Some("api.github.com")
                    && next.port().is_none()
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            })
        } else {
            Policy::limited(4)
        })
        .timeout(Duration::from_secs(10))
        .user_agent("AegisBrowser")
        .build()
        .ok()?;
    let response = client.get(url).send().ok()?;
    if response.status() != StatusCode::OK {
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
    #[ignore = "usa la rete"]
    fn old_owner_still_answers() {
        let old = "https://api.github.com/repos/astroplanet04/AegisBrowser/releases/latest";
        let body = fetch(old).unwrap();
        assert_eq!(offer(RELEASES, &body, "0.0.0").0["state"], "new");
        // Un'installazione della release precedente riceve l'offerta.
        assert_eq!(offer(RELEASES, &body, "0.23.0").0["state"], "new");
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
        let data: Value = serde_json::from_str(&body).unwrap();
        let signed = data["assets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == format!("{}.sig", super::asset()));
        if signed {
            asset.download(&mut file, |_| {}).unwrap();
        } else {
            // Release precedente alla firma: rifiutata prima di scaricare il pacchetto.
            assert_eq!(asset.download(&mut file, |_| {}), Err(UNSIGNED));
            assert_eq!(file.metadata().unwrap().len(), 0);
            asset
                .fetch_verified(&asset_client().unwrap(), &mut file, |_| {})
                .unwrap();
        }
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
    fn only_a_signature_for_this_exact_package_is_accepted() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let key = STANDARD.encode(pair.public_key());
        let hash = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
        let good = hash(b"abc");
        let sign = |name, version, sha: &str| {
            STANDARD.encode(pair.sign(signed_message(name, version, sha).as_bytes()))
        };
        let check = |text: &str| verify_signature(&key, asset(), "v1.0.1", &good, text);
        let valid = sign(asset(), "1.0.1", &good);
        assert_eq!(check(&format!("{valid}\n")), Ok(()));
        // Altra versione, altro pacchetto, contenuto alterato.
        assert_eq!(check(&sign(asset(), "1.0.0", &good)), Err(FORGED));
        assert_eq!(check(&sign("altro.exe", "1.0.1", &good)), Err(FORGED));
        assert_eq!(check(&sign(asset(), "1.0.1", &hash(b"abd"))), Err(FORGED));
        // Una coppia diversa da quella nel codice non vale.
        assert_eq!(
            verify_signature(UPDATE_KEY, asset(), "v1.0.1", &good, &valid),
            Err(FORGED)
        );
        for text in ["", "non base64!", "AAAA", &valid[..84]] {
            assert_eq!(check(text), Err(FORGED));
        }
    }

    #[test]
    fn missing_or_oversized_signature_is_refused() {
        let read = |status, body: &str| read_signature(status, body.as_bytes());
        assert_eq!(read(StatusCode::NOT_FOUND, "Not Found"), Err(UNSIGNED));
        assert_eq!(read(StatusCode::BAD_GATEWAY, ""), Err(NETWORK));
        assert_eq!(read(StatusCode::OK, &"A".repeat(129)), Err(FORGED));
        assert_eq!(read_signature(StatusCode::OK, &[0xff][..]), Err(FORGED));
        let line = "A".repeat(88) + "\n";
        assert_eq!(read(StatusCode::OK, &line), Ok(line.clone()));
    }

    /// Firma prodotta da installer/sign.cjs con la chiave vera su un file di prova.
    #[test]
    fn release_key_matches_the_signing_tool() {
        let hash = format!("{:x}", Sha256::digest(b"abc"));
        let check = |version| {
            verify_signature(
                UPDATE_KEY,
                "prova-firma.txt",
                version,
                &hash,
                "zMK+9v0yL7FrjnAQ+e4x7g+QpaDqeewo/+P6Vqx+Yk3i0UGNiJUuRq+Iqdi3r5fCVI5xxN1nnPIpU65tx8HLBA==",
            )
        };
        assert_eq!(check("v0.0.0"), Ok(()));
        assert_eq!(check("v0.0.1"), Err(FORGED));
    }

    #[test]
    #[ignore = "verifica il file in AEGIS_SIGNED_FILE, usato da check-auto-update.ps1"]
    fn signed_file() {
        let path = std::path::PathBuf::from(std::env::var_os("AEGIS_SIGNED_FILE").unwrap());
        let name = path.file_name().unwrap().to_str().unwrap();
        let signature = std::fs::File::open(path.with_file_name(format!("{name}.sig"))).unwrap();
        let signature = read_signature(StatusCode::OK, signature).unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        let check = |bytes: &[u8], version| {
            let hash = format!("{:x}", Sha256::digest(bytes));
            verify_signature(UPDATE_KEY, name, version, &hash, &signature)
        };
        assert_eq!(check(&bytes, version), Ok(()));
        assert_eq!(check(&bytes, "0.0.0"), Err(FORGED));
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        assert_eq!(check(&bytes, version), Err(FORGED));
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

    #[cfg(target_os = "linux")]
    #[test]
    fn appimage_is_replaced_in_place_only_if_verified() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("AegisBrowser.AppImage");
        std::fs::write(&target, b"vecchia").unwrap();
        let body = b"#!/bin/sh\nexit 0\n";
        let downloaded = dir.path().join("scaricato");
        std::fs::write(&downloaded, body).unwrap();
        let package = Package {
            version: "v1.0.0".into(),
            url: String::new(),
            size: body.len() as u64,
            sha256: format!("{:x}", Sha256::digest(body)),
        };
        install::install_appimage(&package, &downloaded, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), body);
        let mode = std::fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        // Un file cambiato dopo il download non sostituisce quello in uso.
        std::fs::write(&downloaded, b"#!/bin/sh\nexit 1\n").unwrap();
        assert!(install::install_appimage(&package, &downloaded, &target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), body);
        // Nessun file temporaneo rimasto accanto all'AppImage.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn only_a_matching_official_release_can_be_installed() {
        let url = format!(
            "https://github.com/Astroevox/AegisBrowser/releases/download/v1.0.0/{}",
            asset()
        );
        let data = serde_json::json!({
            "tag_name":"v1.0.0", "draft":false, "prerelease":false,
            "assets":[{"name":asset(),"browser_download_url":url,"size":3,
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
            (
                "browser_download_url",
                serde_json::json!(format!(
                    "https://github.com/a/b/AegisBrowser/releases/download/v1.0.0/{}",
                    asset()
                )),
            ),
            (
                "browser_download_url",
                serde_json::json!(format!(
                    "https://github.com/x/AegisBrowser2/releases/download/v1.0.0/{}",
                    asset()
                )),
            ),
            (
                "browser_download_url",
                serde_json::json!(format!(
                    "https://github.com/x/AegisBrowser/releases/download/v1.0.1/{}",
                    asset()
                )),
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
