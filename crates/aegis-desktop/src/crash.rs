//! Registro locale degli arresti anomali. Niente viene inviato in rete: i rapporti
//! restano in `crash/` e li apre o li copia solo l'utente.
use crate::runtime::ProcessFailure;
use serde_json::{Value, json};
use std::{
    backtrace::Backtrace,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const KEEP: usize = 10;
const SEEN: &str = "visti.json";
const MAX_MESSAGE: usize = 4096;
const MAX_REPORT: usize = 64 * 1024;
/// Una pagina che cade di continuo non deve scacciare i rapporti del programma.
const MAX_ENGINE: u32 = 3;

struct Place {
    dir: PathBuf,
    profile: String,
    private: bool,
}
static PLACE: OnceLock<Place> = OnceLock::new();

pub fn dir(root: &Path) -> PathBuf {
    root.join("crash")
}

/// Con `panic=abort` il processo termina subito dopo il gestore: si scrive qui.
pub fn install(root: &Path, profile: &str, private: bool) {
    let place = Place {
        dir: dir(root),
        profile: profile.to_owned(),
        private,
    };
    if PLACE.set(place).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(place) = PLACE.get() {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
                .unwrap_or("messaggio non disponibile");
            let thread = std::thread::current();
            let body = panic_text(
                message,
                &info
                    .location()
                    .map_or("sconosciuta".into(), |l| l.to_string()),
                thread.name().unwrap_or("senza nome"),
                &Backtrace::force_capture().to_string(),
                place.private,
            );
            let _ = write(
                &place.dir,
                "panic",
                &(header("panic", &place.profile) + &body),
            );
        }
        previous(info);
    }));
}

fn panic_text(message: &str, at: &str, thread: &str, trace: &str, private: bool) -> String {
    // Il messaggio può citare testo di una pagina: una finestra privata non lo lascia.
    let message = if private {
        "omesso, finestra privata"
    } else {
        cut(message, MAX_MESSAGE)
    };
    format!("Thread: {thread}\nPosizione: {at}\nMessaggio: {message}\n\nBacktrace:\n{trace}")
}

/// Registra la fine anomala di un processo del motore, senza indirizzi delle pagine.
pub fn engine(failure: &ProcessFailure) {
    static LAST: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));
    let Some(place) = PLACE.get() else { return };
    let Ok(mut last) = LAST.lock() else { return };
    if !accept(&mut last, Instant::now()) {
        return;
    }
    let body = format!(
        "Processo: {}\nMotivo: {}\nCodice di uscita: {} (0x{:08X})\nDettaglio: {}\n",
        failure.process,
        failure.reason,
        failure.exit_code,
        failure.exit_code,
        cut(&failure.detail, 200),
    );
    let _ = write(
        &place.dir,
        "webview",
        &(header("processo del motore", &place.profile) + &body),
    );
}

/// Più viste dello stesso processo segnalano lo stesso evento nello stesso istante.
fn accept(last: &mut (u32, Option<Instant>), now: Instant) -> bool {
    let repeated = last
        .1
        .is_some_and(|t| now.duration_since(t) < Duration::from_secs(2));
    if repeated || last.0 >= MAX_ENGINE {
        return false;
    }
    *last = (last.0 + 1, Some(now));
    true
}

fn header(kind: &str, profile: &str) -> String {
    let [y, mo, d, h, mi, s, _] = utc(now());
    format!(
        "AegisBrowser {}\nOra (UTC): {y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}\nTipo: {kind}\nProfilo: {profile}\nSistema: {} {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// Anno, mese, giorno, ore, minuti, secondi e millisecondi (calendario civile).
fn utc(time: Duration) -> [u64; 7] {
    let (days, rest) = (time.as_secs() / 86400, time.as_secs() % 86400);
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    [
        yoe + era * 400 + u64::from(month <= 2),
        month,
        doy - (153 * mp + 2) / 5 + 1,
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        u64::from(time.subsec_millis()),
    ]
}

/// I nomi si ordinano per data. Tutto il resto nella cartella non è nostro.
fn is_report(name: &str) -> bool {
    name.strip_suffix("-panic.txt")
        .or_else(|| name.strip_suffix("-webview.txt"))
        .is_some_and(|stamp| {
            stamp.len() > 19 && stamp.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        })
}

fn reports(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_report(name))
        .collect();
    names.sort();
    names
}

fn write(dir: &Path, kind: &str, body: &str) -> io::Result<()> {
    use io::Write;
    fs::create_dir_all(dir)?;
    let [y, mo, d, h, mi, s, ms] = utc(now());
    let stamp = format!(
        "{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}-{ms:03}-{}",
        std::process::id()
    );
    let mut file = (0..100)
        .map(|n| dir.join(format!("{stamp}-{n:02}-{kind}.txt")))
        .find_map(|path| fs::File::create_new(path).ok())
        .ok_or(io::ErrorKind::AlreadyExists)?;
    file.write_all(cut(body, MAX_REPORT).as_bytes())?;
    file.sync_all()?;
    let names = reports(dir);
    for old in &names[..names.len().saturating_sub(KEEP)] {
        let _ = fs::remove_file(dir.join(old));
    }
    Ok(())
}

/// I rapporti non ancora mostrati, una volta sola. Il confronto è per nome e non per
/// data, così un orologio spostato indietro non nasconde un arresto nuovo.
pub fn notice(dir: &Path) -> Option<Value> {
    let names = reports(dir);
    let seen: Vec<String> = fs::read(dir.join(SEEN))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default();
    let fresh: Vec<&String> = names.iter().filter(|n| !seen.contains(n)).collect();
    // L'arresto del programma conta più di una pagina caduta.
    let shown = fresh
        .iter()
        .rfind(|n| n.ends_with("-panic.txt"))
        .or(fresh.last())?;
    let text = fs::read(dir.join(shown)).ok()?;
    let _ = crate::files::replace(&dir.join(SEEN), json!(names).to_string().as_bytes());
    Some(json!({
        "count": fresh.len(),
        "panic": shown.ends_with("-panic.txt"),
        "text": String::from_utf8_lossy(&text),
    }))
}

pub fn count(dir: &Path) -> usize {
    reports(dir).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_calendar() {
        let at = |s| utc(Duration::from_secs(s));
        assert_eq!(at(0), [1970, 1, 1, 0, 0, 0, 0]);
        assert_eq!(at(951_782_399), [2000, 2, 28, 23, 59, 59, 0]);
        assert_eq!(at(951_782_400), [2000, 2, 29, 0, 0, 0, 0]);
        assert_eq!(at(1_798_502_399), [2026, 12, 28, 23, 59, 59, 0]);
        assert_eq!(at(4_107_542_400), [2100, 3, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn at_most_ten_reports_and_nothing_else_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        fs::write(dir.join("appunti.txt"), "mio").unwrap();
        for i in 0..25 {
            write(
                dir,
                if i % 2 == 0 { "panic" } else { "webview" },
                &format!("n{i}"),
            )
            .unwrap();
        }
        let names = reports(dir);
        assert_eq!(names.len(), KEEP);
        assert_eq!(
            fs::read_to_string(dir.join(names.last().unwrap())).unwrap(),
            "n24"
        );
        assert!(dir.join("appunti.txt").is_file());
    }

    #[test]
    fn simultaneous_reports_are_all_written() {
        let dir = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for _ in 0..KEEP {
                scope.spawn(|| write(dir.path(), "panic", "x").unwrap());
            }
        });
        assert_eq!(count(dir.path()), KEEP);
    }

    #[test]
    fn each_crash_is_announced_once() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert!(notice(dir).is_none());
        write(dir, "panic", "primo").unwrap();
        write(dir, "webview", "pagina").unwrap();
        let shown = notice(dir).unwrap();
        assert_eq!(
            (shown["count"].as_u64(), shown["text"].as_str()),
            (Some(2), Some("primo"))
        );
        assert!(notice(dir).is_none());
        // Un rapporto con data precedente (orologio spostato) è comunque nuovo.
        fs::write(
            dir.join("20200101-000000-000-1-00-panic.txt"),
            "vecchia data",
        )
        .unwrap();
        assert_eq!(notice(dir).unwrap()["text"], "vecchia data");
        fs::write(dir.join(SEEN), "rotto").unwrap();
        assert!(notice(dir).is_some());
    }

    #[test]
    fn reports_are_bounded_and_private_windows_leave_no_text() {
        let long = "è".repeat(MAX_MESSAGE);
        assert!(panic_text(&long, "a.rs:1:1", "main", "", false).len() < MAX_MESSAGE + 200);
        let hidden = panic_text("https://segreto.example/", "a.rs:1:1", "main", "x", true);
        assert!(!hidden.contains("segreto") && hidden.contains("a.rs:1:1"));
    }

    #[test]
    fn repeated_engine_failures_are_limited() {
        let mut last = (0, None);
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let taken = [0, 1, 3, 6, 9, 12].map(|s| accept(&mut last, at(s)));
        assert_eq!(taken, [true, false, true, true, false, false]);
    }
}
