//! Opzioni del motore, uguali per tutte le finestre che condividono un profilo.
//! WebView2 rifiuta una vista con argomenti diversi da quelli del processo già
//! aperto: la prima finestra fissa le opzioni e le altre le copiano.
//! Gli argomenti sono costanti: mai testo preso da pagine, percorsi o preferenze.
use crate::{
    doh::{self, Doh},
    files,
};
use serde_json::json;
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    sync::OnceLock,
    time::{Duration, Instant},
};
use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows};

const LOCK: &str = "engine.lock";
const ACTIVE: &str = "engine-active";
/// Dopo la chiusura i processi del motore restano vivi per qualche secondo.
const EXIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Options {
    compact: bool,
    doh: Doh,
    /// Falso se il motore non ha accettato la scelta del DNS.
    applied: bool,
}

struct State {
    options: Options,
    // Resta aperto finché il processo è vivo: segnala una finestra sul profilo.
    _lock: Option<File>,
}
static STATE: OnceLock<State> = OnceLock::new();

/// `dir` è la cartella dati del motore, `settings` quella con le preferenze: sono
/// diverse solo nelle finestre private, che seguono le scelte del loro profilo.
pub fn start(dir: &Path, settings: &Path) {
    STATE.get_or_init(|| join(dir, settings));
}

fn wanted(settings: &Path) -> Options {
    Options {
        compact: !settings.join("engine-standard").is_file(),
        doh: doh::load(settings),
        applied: true,
    }
}

fn active(dir: &Path) -> Option<Options> {
    let raw = fs::read(dir.join(ACTIVE)).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    Some(Options {
        compact: value["compact"].as_bool()?,
        doh: Doh::parse(value["dns"].as_str()?)?,
        applied: value["applied"].as_bool()?,
    })
}

fn open(dir: &Path, share: u32) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(share)
        .open(dir.join(LOCK))
}

fn join(dir: &Path, settings: &Path) -> State {
    let _ = fs::create_dir_all(dir);
    let mut options = wanted(settings);
    // L'esclusiva riesce solo se nessun'altra finestra usa questo profilo.
    if let Ok(alone) = open(dir, 0) {
        if active(dir).is_some_and(|old| old.compact != options.compact) {
            doh::wait_stopped(dir, EXIT);
        }
        options.applied = doh::apply(dir, &options.doh, EXIT).is_ok();
        let body = json!({
            "compact": options.compact, "dns": options.doh.text(), "applied": options.applied
        });
        let _ = files::replace(&dir.join(ACTIVE), body.to_string().as_bytes());
        drop(alone);
    }
    // Chi ha l'esclusiva può restare in attesa del motore: si aspetta un po' di più.
    let end = Instant::now() + EXIT + EXIT;
    let lock = loop {
        match open(dir, 3) {
            Ok(file) => break Some(file),
            Err(e) if e.raw_os_error() == Some(32) && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => break None,
        }
    };
    // Con il file aperto nessuno può più cambiare le opzioni.
    State {
        options: active(dir).unwrap_or(options),
        _lock: lock,
    }
}

pub fn save(standard: &Path, compact: bool) -> io::Result<()> {
    if compact {
        match fs::remove_file(standard) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    } else {
        fs::write(standard, [])
    }
}

pub fn status(standard: &Path, failed: bool) -> String {
    let active = STATE.get().is_some_and(|s| s.options.compact);
    format!("engineStatus({active},{},{failed})", !standard.is_file())
}

/// Stato del DNS per le impostazioni: scelta salvata, scelta in uso, esito.
pub fn dns_status(settings: &Path, failed: bool) -> serde_json::Value {
    let options = STATE.get().map(|s| &s.options);
    json!({
        "selected": doh::load(settings).text(),
        "active": options.map_or("auto", |o| o.doh.text()),
        "applied": options.is_none_or(|o| o.applied),
        "failed": failed,
    })
}

/// Grafica e rete girano nel processo principale del motore invece che in due
/// processi a parte: 2 voci in meno in Gestione attività e circa 15 MB risparmiati.
/// Archiviazione e Crashpad di WebView2 non hanno un'opzione equivalente.
const MERGED: &str = "--in-process-gpu --enable-features=NetworkServiceInProcess2";
/// Il minimo di RAM: niente accelerazione grafica, un renderer per sito e meno
/// codice conservato da V8. Video e WebGL passano alla CPU.
const COMPACT: &str = "--js-flags=--optimize-for-size --disable-gpu --process-per-site \
                       --in-process-gpu --enable-features=NetworkServiceInProcess2";

pub fn builder(ctx: &mut WebContext) -> WebViewBuilder<'_> {
    let args = if STATE.get().is_some_and(|s| s.options.compact) {
        COMPACT
    } else {
        MERGED
    };
    WebViewBuilder::new_with_web_context(ctx)
        .with_browser_extensions_enabled(true)
        .with_additional_browser_args(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_modes_merge_graphics_and_network() {
        assert!(COMPACT.ends_with(&format!(" {MERGED}")));
        assert!(!COMPACT.contains("  "));
    }
    #[test]
    fn preference_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("engine-standard");
        save(&path, false).unwrap();
        assert!(path.is_file());
        save(&path, true).unwrap();
        save(&path, true).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn open_windows_keep_the_same_options() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let first = join(dir, dir);
        assert!(first.options.compact);
        // Cambiano le preferenze, ma una finestra è ancora aperta.
        save(&dir.join("engine-standard"), false).unwrap();
        doh::save(dir, &Doh::Quad9).unwrap();
        let second = join(dir, dir);
        assert_eq!(first.options, second.options);
        drop(first);
        assert_eq!(join(dir, dir).options, second.options);
        drop(second);
        let next = join(dir, dir).options;
        assert!(!next.compact && next.applied);
        assert_eq!(next.doh, Doh::Quad9);
    }

    #[test]
    fn simultaneous_starts_agree() {
        let temp = tempfile::tempdir().unwrap();
        doh::save(temp.path(), &Doh::Google).unwrap();
        let gate = std::sync::Barrier::new(8);
        let open: Vec<State> = std::thread::scope(|scope| {
            let all: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        gate.wait();
                        join(temp.path(), temp.path())
                    })
                })
                .collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        for state in &open {
            assert!(state._lock.is_some());
            assert_eq!(state.options, open[0].options);
            assert_eq!(state.options.doh, Doh::Google);
        }
    }

    #[test]
    fn private_windows_follow_their_profile() {
        let temp = tempfile::tempdir().unwrap();
        let (own, profile) = (
            temp.path().join("Private-1"),
            temp.path().join("WebProfile"),
        );
        doh::save(&profile, &Doh::Cloudflare).unwrap();
        assert_eq!(join(&own, &profile).options.doh, Doh::Cloudflare);
        assert!(own.join("EBWebView/Local State").is_file());
        assert!(!profile.join("EBWebView").exists());
    }
}
