//! Gestore delle password: archivio cifrato, richieste delle pagine e comandi
//! della barra. Comune a Windows, Linux e macOS.
//!
//! La pagina segnala soltanto che esiste un modulo o che è stato inviato. Sito,
//! scheda e momento li decide questo modulo, con l'indirizzo dato dal motore.
//! La barra riceve i nomi utente; una password in chiaro solo su richiesta.
use crate::{Msg, runtime};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event_loop::EventLoopProxy,
};
use url::Url;
use wry::WebView;

const FILE: &str = "passwords.vault";
const LOCK: &str = "passwords.lock";
const MAGIC: &[u8] = b"AEGP1";
const MAX_FILE: usize = 16 * 1024 * 1024;
const MAX_CSV: u64 = 8 * 1024 * 1024;
const MAX_LOGINS: usize = 10_000;
const MAX_NEVER: usize = 2_000;
const MAX_SITE: usize = 300;
const MAX_USER: usize = 512;
const MAX_SECRET: usize = 1024;
/// Un messaggio valido più lungo non esiste: utente e password hanno un limite.
const MAX_MESSAGE: usize = 12 * 1024;
const POLL: Duration = Duration::from_millis(900);
const POLLS: u32 = 20;
const KEEP_OFFER: Duration = Duration::from_secs(300);
const CLIPBOARD: Duration = Duration::from_secs(30);

// ----------------------------------------------------------------------- Archivio

#[derive(Clone, Serialize, Deserialize)]
struct Login {
    id: u64,
    /// Origine esatta: schema, host ed eventuale porta.
    site: String,
    user: String,
    password: String,
    updated: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Data {
    next: u64,
    logins: Vec<Login>,
    never: Vec<String>,
}

/// Chiave dell'archivio e la sua copia protetta dal sistema.
struct Key {
    sealed: Vec<u8>,
    cipher: aead::LessSafeKey,
}

#[derive(PartialEq, Eq, Debug)]
enum Verdict {
    Known,
    Excluded,
    New,
    Update,
}

impl Data {
    fn position(&self, site: &str, user: &str) -> Option<usize> {
        self.logins
            .iter()
            .position(|l| l.site == site && l.user == user)
    }

    /// Cambio password: spesso il modulo non mostra il nome utente. Con una sola
    /// password salvata per il sito si intende quella, e la barra lo chiede.
    fn guess_user(&self, site: &str) -> String {
        let mut here = self.logins.iter().filter(|l| l.site == site);
        match (here.next(), here.next()) {
            (Some(only), None) => only.user.clone(),
            _ => String::new(),
        }
    }

    fn judge(&self, site: &str, user: &str, password: &str) -> Verdict {
        match self.position(site, user) {
            Some(i) if self.logins[i].password == password => Verdict::Known,
            _ if self.never.iter().any(|n| n == site) => Verdict::Excluded,
            Some(_) => Verdict::Update,
            None => Verdict::New,
        }
    }

    fn store(&mut self, site: &str, user: &str, password: &str) -> Result<(), String> {
        // Una password generata e salvata prima di conoscere il nome utente.
        let nameless = |l: &Login| l.site == site && l.user.is_empty() && l.password == password;
        let same = self.position(site, user);
        if let Some(i) = same.or_else(|| self.logins.iter().position(nameless)) {
            self.logins[i].user = user.to_owned();
            self.logins[i].password = password.to_owned();
            self.logins[i].updated = now();
            return Ok(());
        }
        if self.logins.len() >= MAX_LOGINS {
            return Err(format!(
                "L’archivio è pieno: massimo {MAX_LOGINS} password."
            ));
        }
        self.next += 1;
        self.logins.push(Login {
            id: self.next,
            site: site.to_owned(),
            user: user.to_owned(),
            password: password.to_owned(),
            updated: now(),
        });
        Ok(())
    }

    fn names(&self, site: &str) -> Vec<Value> {
        let here = self.logins.iter().filter(|l| l.site == site);
        here.map(|l| json!({"id": l.id, "user": l.user})).collect()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn broken() -> String {
    "L’archivio delle password è danneggiato o appartiene a un altro utente del PC.".to_owned()
}

fn failed(error: io::Error) -> String {
    format!("Impossibile usare l’archivio delle password: {error}")
}

fn cipher(raw: &[u8]) -> Result<aead::LessSafeKey, String> {
    aead::UnboundKey::new(&aead::AES_256_GCM, raw)
        .map(aead::LessSafeKey::new)
        .map_err(|_| broken())
}

fn new_key() -> Result<Key, String> {
    let error = || "Il sistema non è riuscito a proteggere la chiave.".to_owned();
    let mut raw = [0; 32];
    SystemRandom::new().fill(&mut raw).map_err(|_| error())?;
    Ok(Key {
        sealed: runtime::protect(&raw).map_err(|_| error())?,
        cipher: cipher(&raw)?,
    })
}

/// Formato: firma, lunghezza e copia protetta della chiave, nonce, testo cifrato.
/// Firma e chiave protetta sono autenticate insieme al contenuto.
fn seal(key: &Key, data: &Data) -> Result<Vec<u8>, String> {
    let error = || "Errore durante la cifratura.".to_owned();
    let size = u16::try_from(key.sealed.len()).map_err(|_| error())?;
    let head = [MAGIC, &size.to_le_bytes(), &key.sealed].concat();
    let mut nonce = [0; aead::NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).map_err(|_| error())?;
    let mut body = serde_json::to_vec(data).map_err(|_| error())?;
    key.cipher
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(&head),
            &mut body,
        )
        .map_err(|_| error())?;
    let file = [head.as_slice(), &nonce, &body].concat();
    if file.len() > MAX_FILE {
        return Err("L’archivio delle password è troppo grande.".to_owned());
    }
    Ok(file)
}

fn unseal(file: &[u8]) -> Result<(Data, Key), String> {
    let (size, rest) = file
        .strip_prefix(MAGIC)
        .and_then(|rest| rest.split_first_chunk::<2>())
        .ok_or_else(broken)?;
    let size = usize::from(u16::from_le_bytes(*size));
    let (sealed, rest) = rest.split_at_checked(size).ok_or_else(broken)?;
    let (nonce, body) = rest
        .split_first_chunk::<{ aead::NONCE_LEN }>()
        .ok_or_else(broken)?;
    let raw = runtime::unprotect(sealed).map_err(|_| broken())?;
    let key = Key {
        sealed: sealed.to_vec(),
        cipher: cipher(&raw)?,
    };
    let mut body = body.to_vec();
    let plain = key
        .cipher
        .open_in_place(
            aead::Nonce::assume_unique_for_key(*nonce),
            aead::Aad::from(&file[..MAGIC.len() + 2 + size]),
            &mut body,
        )
        .map_err(|_| broken())?;
    Ok((serde_json::from_slice(plain).map_err(|_| broken())?, key))
}

#[derive(Clone)]
struct Vault {
    dir: PathBuf,
}

impl Vault {
    fn load(&self) -> Result<(Data, Option<Key>), String> {
        let path = self.dir.join(FILE);
        match insist(|| fs::metadata(&path)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Data::default(), None)),
            Err(e) => return Err(failed(e)),
            Ok(info) if info.len() > MAX_FILE as u64 => return Err(broken()),
            Ok(_) => {}
        }
        let (data, key) = unseal(&insist(|| fs::read(&path)).map_err(failed)?)?;
        Ok((data, Some(key)))
    }

    fn read(&self) -> Result<Data, String> {
        self.load().map(|(data, _)| data)
    }

    /// Legge, modifica e riscrive tenendo il blocco: le finestre di Aegis sono
    /// processi diversi sullo stesso file. Un archivio illeggibile non viene
    /// mai sovrascritto.
    fn edit<T>(&self, change: impl FnOnce(&mut Data) -> Result<T, String>) -> Result<T, String> {
        let _held = self.lock()?;
        let (mut data, key) = self.load()?;
        let result = change(&mut data)?;
        let key = key.map_or_else(new_key, Ok)?;
        let bytes = seal(&key, &data)?;
        write(&self.dir.join(FILE), &bytes).map_err(failed)?;
        Ok(result)
    }

    fn lock(&self) -> Result<fs::File, String> {
        fs::create_dir_all(&self.dir).map_err(failed)?;
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join(LOCK))
            .map_err(failed)?;
        for _ in 0..100 {
            if file.try_lock().is_ok() {
                return Ok(file);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err("Un’altra finestra sta usando l’archivio delle password. Riprova.".to_owned())
    }

    /// Mette da parte un archivio illeggibile, senza cancellarlo.
    fn set_aside(&self) -> Result<(), String> {
        let _held = self.lock()?;
        if self.load().is_ok() {
            return Ok(());
        }
        let old = self.dir.join(format!("{FILE}.{}.old", now()));
        insist(|| fs::rename(self.dir.join(FILE), &old)).map_err(failed)
    }
}

/// Il file nuovo sostituisce il vecchio solo quando è completo sul disco.
/// Su Linux e macOS nasce leggibile soltanto dall'utente.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    // Con persist, e non rename, il file perde l'attributo "temporaneo" di
    // Windows, che lo farebbe saltare ad alcuni backup.
    let mut ready = Some(file.into_temp_path());
    insist(|| match ready.take().map(|file| file.persist(path)) {
        Some(Err(e)) => {
            ready = Some(e.path);
            Err(e.error)
        }
        _ => Ok(()),
    })
}

/// Windows rifiuta di sostituire un file che qualcuno sta leggendo: un'altra
/// finestra, l'antivirus, un backup. Dura un attimo, quindi si riprova.
fn insist<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // Accesso negato, file in uso.
    let busy = |e: &io::Error| cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32));
    for _ in 0..100 {
        match action() {
            Err(e) if busy(&e) => std::thread::sleep(Duration::from_millis(10)),
            result => return result,
        }
    }
    action()
}

// ---------------------------------------------------------------------- Controlli

/// Origine esatta di un indirizzo. Solo HTTPS, oppure HTTP su localhost.
fn origin(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    let local = url.scheme() == "http" && url.host_str() == Some("localhost");
    if url.scheme() != "https" && !local {
        return None;
    }
    url.host()?;
    Some(url.origin().ascii_serialization()).filter(|site| site.len() <= MAX_SITE)
}

/// Sito scritto a mano: senza schema vale HTTPS.
fn typed_origin(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.contains("://") {
        origin(raw)
    } else {
        origin(&format!("https://{raw}"))
    }
}

fn valid_user(user: &str) -> bool {
    user.len() <= MAX_USER && !user.chars().any(char::is_control)
}

fn valid_secret(password: &str) -> bool {
    !password.is_empty()
        && password.len() <= MAX_SECRET
        && !password.chars().any(|c| matches!(c, '\0' | '\r' | '\n'))
}

/// Frena una pagina che manda messaggi a raffica: 30 ogni 10 secondi.
#[derive(Default)]
pub struct Gate {
    since: Cell<Option<Instant>>,
    count: Cell<u32>,
}

impl Gate {
    fn pass(&self, now: Instant) -> bool {
        let recent = |t: Instant| now.saturating_duration_since(t) < Duration::from_secs(10);
        if !self.since.get().is_some_and(recent) {
            self.since.set(Some(now));
            self.count.set(0);
        }
        self.count.set(self.count.get().saturating_add(1));
        self.count.get() <= 30
    }
}

/// Ciò che la pagina può dire. Le coordinate sono decimillesimi della vista.
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Note {
    Form {
        on: bool,
    },
    Focus {
        x: u16,
        top: u16,
        bottom: u16,
        fresh: bool,
        max: u8,
    },
    Leave,
    User {
        u: String,
    },
    Submit {
        u: String,
        p: String,
    },
}

impl Note {
    fn valid(&self) -> bool {
        match self {
            Self::Form { .. } | Self::Leave => true,
            Self::Focus { x, top, bottom, .. } => [x, top, bottom].iter().all(|&&v| v <= 10_000),
            Self::User { u } => !u.is_empty() && valid_user(u),
            Self::Submit { u, p } => valid_user(u) && valid_secret(p),
        }
    }
}

/// Vuoto nelle finestre private: lì lo script non viene proprio inserito.
static TOKEN: OnceLock<String> = OnceLock::new();

/// Script per i documenti principali. Il codice casuale distingue i suoi
/// messaggi da quelli delle cornici interne, che su WebKit usano lo stesso canale.
pub fn page_script() -> String {
    match TOKEN.get() {
        Some(token) if !token.is_empty() => {
            include_str!("passwords_page.js").replace("__TOKEN__", token)
        }
        _ => String::new(),
    }
}

/// Controlla un messaggio della pagina. `source` è l'indirizzo dato dal motore.
pub fn message(id: u64, gate: &Gate, body: &str, source: &str) -> Option<Event> {
    let token = TOKEN.get().filter(|t| !t.is_empty())?;
    let raw = body.strip_prefix("pwd:")?;
    let raw = raw.strip_prefix(token.as_str())?.strip_prefix(':')?;
    // Solo i messaggi autentici consumano la quota, o una pagina rumorosa
    // farebbe perdere quelli veri.
    if raw.len() > MAX_MESSAGE || !gate.pass(Instant::now()) {
        return None;
    }
    let note: Note = serde_json::from_str(raw).ok()?;
    note.valid()
        .then(|| origin(source))
        .flatten()
        .map(|site| Event::Page(id, site, note))
}

// ---------------------------------------------------------------------- Generatore

const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS: &[u8] = b"23456789";
const SYMBOLS: &[u8] = b"!@#$%&*-_=+?";

/// Password casuale con almeno un carattere per tipo, senza simboli ambigui.
fn generate(length: usize, symbols: bool) -> Result<String, String> {
    let random = SystemRandom::new();
    let mut classes = vec![LOWER, UPPER, DIGITS];
    if symbols {
        classes.push(SYMBOLS);
    }
    let all = classes.concat();
    // Si scartano i valori oltre l'ultimo multiplo, così ogni carattere è equiprobabile.
    let limit = 256 - 256 % all.len();
    let length = length.clamp(8, 64);
    loop {
        let mut out = Vec::with_capacity(length);
        while out.len() < length {
            let mut bytes = [0; 64];
            random
                .fill(&mut bytes)
                .map_err(|_| "Generatore casuale non disponibile.".to_owned())?;
            let usable = bytes.iter().map(|&b| usize::from(b)).filter(|&b| b < limit);
            out.extend(usable.map(|b| all[b % all.len()]).take(length - out.len()));
        }
        if classes.iter().all(|c| out.iter().any(|b| c.contains(b))) {
            return String::from_utf8(out).map_err(|e| e.to_string());
        }
    }
}

// ----------------------------------------------------------------------------- CSV

/// Righe di un CSV (RFC 4180): virgolette raddoppiate e a capo dentro i campi.
fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().next().unwrap_or_default();
    // I fogli di calcolo italiani risalvano con il punto e virgola.
    let separator = if first.contains(',') || !first.contains(';') {
        ','
    } else {
        ';'
    };
    let (mut rows, mut row, mut field) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut started) = (false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
        } else if c == '"' && field.is_empty() {
            (quoted, started) = (true, true);
        } else if c == separator {
            row.push(std::mem::take(&mut field));
            started = true;
        } else if c == '\n' || c == '\r' {
            if started || !field.is_empty() {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            started = false;
        } else {
            field.push(c);
        }
    }
    if quoted {
        return Err("Il file CSV è incompleto: manca una virgoletta di chiusura.".to_owned());
    }
    if started || !field.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Imported {
    added: usize,
    known: usize,
    different: usize,
    skipped: usize,
    notes: usize,
}

impl Imported {
    fn text(&self) -> String {
        let mut parts = vec![format!("Importate {} password", self.added)];
        for (count, what) in [
            (self.known, "già presenti"),
            (
                self.different,
                "diverse da quelle salvate e lasciate com’erano",
            ),
            (self.skipped, "saltate perché non valide o non HTTPS"),
            (self.notes, "con note, che Aegis non conserva"),
        ] {
            if count > 0 {
                parts.push(format!("{count} {what}"));
            }
        }
        format!(
            "{}. Il file CSV contiene le password in chiaro: ora eliminalo.",
            parts.join(", ")
        )
    }
}

/// Accetta le esportazioni di Chrome, Edge, Firefox, Safari e Bitwarden.
fn import_csv(data: &mut Data, text: &str) -> Result<Imported, String> {
    let rows = parse_csv(text)?;
    let head: Vec<String> = rows
        .first()
        .map(|r| r.iter().map(|c| c.trim().to_lowercase()).collect())
        .unwrap_or_default();
    let column = |names: &[&str]| head.iter().position(|h| names.contains(&h.as_str()));
    let (Some(url), Some(user), Some(password)) = (
        column(&["url", "login_uri"]),
        column(&["username", "login_username"]),
        column(&["password", "login_password"]),
    ) else {
        return Err("Il file non ha le colonne url, username e password.".to_owned());
    };
    let note = column(&["note", "notes"]);
    let mut result = Imported::default();
    // Indice in memoria: con migliaia di righe la ricerca lineare è lenta.
    let mut known: HashMap<(String, String), String> = data
        .logins
        .iter()
        .map(|l| ((l.site.clone(), l.user.clone()), l.password.clone()))
        .collect();
    for row in &rows[1..] {
        let cell = |i: usize| row.get(i).map(String::as_str).unwrap_or_default();
        let (user, password) = (cell(user).trim(), cell(password));
        let site = origin(cell(url)).filter(|_| valid_user(user) && valid_secret(password));
        let Some(site) = site else {
            result.skipped += 1;
            continue;
        };
        match known.get(&(site.clone(), user.to_owned())) {
            Some(old) if old == password => result.known += 1,
            Some(_) => result.different += 1,
            None if data.logins.len() >= MAX_LOGINS => {
                return Err(format!("Troppe password: il massimo è {MAX_LOGINS}."));
            }
            None => {
                data.next += 1;
                data.logins.push(Login {
                    id: data.next,
                    site: site.clone(),
                    user: user.to_owned(),
                    password: password.to_owned(),
                    updated: now(),
                });
                known.insert((site, user.to_owned()), password.to_owned());
                result.added += 1;
                result.notes += usize::from(note.is_some_and(|n| !cell(n).trim().is_empty()));
            }
        }
    }
    Ok(result)
}

/// Le stesse colonne di Chrome, così il file si può importare altrove.
fn export_csv(data: &Data) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = String::from("name,url,username,password\r\n");
    for login in &data.logins {
        let name = login.site.split("://").nth(1).unwrap_or(&login.site);
        let url = format!("{}/", login.site);
        let cells = [name, &url, &login.user, &login.password].map(quote);
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Nelle prove automatiche la finestra di sistema non si può pilotare.
fn qa_file(name: &str) -> Option<PathBuf> {
    let path = cfg!(feature = "qa").then(|| std::env::var_os(name))?;
    path.map(PathBuf::from)
}

fn pick_import() -> Option<PathBuf> {
    qa_file("AEGIS_QA_IMPORT").or_else(|| {
        rfd::FileDialog::new()
            .set_title("Scegli il file CSV esportato dal browser")
            .add_filter("Password CSV", &["csv"])
            .pick_file()
    })
}

fn pick_export() -> Option<PathBuf> {
    qa_file("AEGIS_QA_EXPORT").or_else(|| {
        rfd::FileDialog::new()
            .set_title("Salva le password in chiaro")
            .set_file_name("password-aegis.csv")
            .add_filter("Password CSV", &["csv"])
            .save_file()
    })
}

fn import_file(vault: &Vault, path: &Path) -> Result<String, String> {
    if fs::metadata(path).map_err(failed)?.len() > MAX_CSV {
        return Err("Il file è troppo grande (massimo 8 MB).".to_owned());
    }
    let text = String::from_utf8(fs::read(path).map_err(failed)?)
        .map_err(|_| "Il file non è un CSV in formato UTF-8.".to_owned())?;
    vault.edit(|data| import_csv(data, &text).map(|r| r.text()))
}

fn export_file(vault: &Vault, path: &Path) -> Result<String, String> {
    let data = vault.read()?;
    write(path, export_csv(&data).as_bytes())
        .map_err(|e| format!("Impossibile scrivere il file: {e}"))?;
    Ok(format!(
        "Esportate {} password in chiaro. Elimina il file appena hai finito.",
        data.logins.len()
    ))
}

// ---------------------------------------------------------------------- Controllore

pub enum Event {
    /// Scheda, origine data dal motore e contenuto già controllato.
    Page(u64, String, Note),
    /// È ora di guardare se il modulo inviato c'è ancora.
    Check(u64),
    Probe(u64, String),
    Wipe(u32),
    Script(String),
}

/// Comandi della barra, l'unica che può inviarli.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Command {
    List,
    Reveal {
        id: u64,
    },
    Copy {
        id: u64,
    },
    Save {
        id: Option<u64>,
        site: String,
        user: String,
        password: String,
    },
    Delete {
        id: u64,
    },
    /// Toglie un sito dalle eccezioni.
    Allow {
        site: String,
    },
    Generate {
        length: usize,
        symbols: bool,
    },
    Import,
    Export,
    Reset,
    /// Compila la scheda visibile con una password salvata.
    Fill {
        id: u64,
    },
    /// Compila la scheda visibile con una password nuova.
    Fresh {
        length: usize,
    },
    /// Risposte alla richiesta di salvataggio.
    Keep,
    Never,
    Later,
}

struct Secret {
    site: String,
    user: String,
    password: String,
}

/// Invio in attesa di sapere se l'accesso è riuscito.
struct Attempt {
    secret: Secret,
    polls: u32,
    /// Controlli consecutivi senza più campi password.
    gone: u32,
    _alive: Arc<()>,
}

/// Quello che il controllore usa della finestra.
/// Numero della vista del pannello laterale, uguale in tutte e due le versioni.
const SIDE_VIEW: u64 = 900_000_000;

pub struct Host<'a> {
    pub views: &'a HashMap<u64, WebView>,
    /// Il sito aperto nel pannello laterale: riceve le password come una scheda.
    pub side: Option<&'a WebView>,
    pub current: u64,
    pub scale: f64,
    pub proxy: &'a EventLoopProxy<Msg>,
}

impl Host<'_> {
    fn view(&self, id: u64) -> Option<&WebView> {
        if id == SIDE_VIEW {
            self.side
        } else {
            self.views.get(&id)
        }
    }

    /// Vero per la scheda in primo piano e per il pannello laterale aperto.
    fn shown(&self, id: u64) -> bool {
        self.current == id || (id == SIDE_VIEW && self.side.is_some())
    }

    /// Origine mostrata adesso dalla scheda.
    fn site(&self, id: u64) -> Option<String> {
        origin(&self.view(id)?.url().ok()?)
    }

    fn later(&self, wait: Duration, event: Event) {
        let reply = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let _ = reply.send_event(Msg::Passwords(event));
        });
    }
}

pub struct Passwords {
    vault: Vault,
    private: bool,
    /// Opzione «Salva e compila le password».
    pub on: bool,
    tries: HashMap<u64, Attempt>,
    /// Nome utente scritto nel primo passo di un accesso in due pagine.
    names: HashMap<u64, (String, String, Instant)>,
    offers: HashMap<u64, (Secret, Instant)>,
    copied: Option<(u32, String)>,
}

fn call(name: &str, args: &[Value]) -> String {
    let args: Vec<String> = args.iter().map(Value::to_string).collect();
    format!("passwords.{name}({});", args.join(","))
}

fn outcome(result: Result<String, String>) -> String {
    let bad = result.is_err();
    call("notice", &[json!(result.unwrap_or_else(|e| e)), json!(bad)])
}

/// La pagina ricontrolla l'origine prima di ogni altra cosa: se nel frattempo
/// è cambiata, la password resta nello script e non tocca il documento nuovo.
/// In modalità strict il codice chiamato dalla pagina non risale a questo testo.
fn fill_script(site: &str, user: &str, password: &str, fresh: bool) -> String {
    format!(
        "(()=>{{'use strict';if(window!==window.top||location.origin!=={})return'moved';return window.__aegisLogin?.fill({},{},{fresh})===true?'done':'empty'}})()",
        json!(site),
        json!(user),
        json!(password)
    )
}

/// Compila la scheda. Se non c'era niente da compilare, il pulsante nella barra
/// era rimasto da una pagina precedente, per esempio da un documento isolato.
fn fill(view: &WebView, proxy: &EventLoopProxy<Msg>, id: u64, script: &str) {
    let reply = proxy.clone();
    let _ = view.evaluate_script_with_callback(script, move |result| {
        if result.contains("empty") {
            let code = call("tab", &[json!(id), Value::Null]);
            let _ = reply.send_event(Msg::Passwords(Event::Script(code)));
        }
    });
    let _ = view.focus();
}

impl Passwords {
    pub fn new(dir: &Path, private: bool) -> Self {
        TOKEN.get_or_init(|| {
            let mut raw = [0; 16];
            if private || SystemRandom::new().fill(&mut raw).is_err() {
                return String::new();
            }
            raw.iter().map(|b| format!("{b:02x}")).collect()
        });
        Self {
            vault: Vault {
                dir: dir.to_owned(),
            },
            private,
            on: false,
            tries: HashMap::new(),
            names: HashMap::new(),
            offers: HashMap::new(),
            copied: None,
        }
    }

    /// Alla chiusura gli appunti non devono restare pieni.
    pub fn close(&mut self) {
        if let Some((ticket, secret)) = self.copied.take() {
            runtime::clear_secret(ticket, &secret);
        }
    }

    /// Restituisce il codice da eseguire nella barra.
    pub fn event(&mut self, event: Event, host: &Host) -> Option<String> {
        self.offers
            .retain(|id, (_, at)| host.view(*id).is_some() && at.elapsed() < KEEP_OFFER);
        match event {
            Event::Page(id, site, note) => self.page(id, site, note, host),
            Event::Check(id) => {
                let attempt = self.tries.get_mut(&id)?;
                attempt.polls += 1;
                let view = host.view(id).filter(|_| attempt.polls <= POLLS);
                let Some(view) = view else {
                    self.tries.remove(&id);
                    return None;
                };
                let reply = host.proxy.clone();
                let _ = view.evaluate_script_with_callback(
                    "document.readyState==='loading'||!window.__aegisLogin?'wait':window.__aegisLogin.open()?'open':'gone'",
                    move |state| {
                        let _ = reply.send_event(Msg::Passwords(Event::Probe(id, state)));
                    },
                );
                None
            }
            Event::Probe(id, state) => {
                let attempt = self.tries.get_mut(&id)?;
                attempt.gone = if state.contains("gone") {
                    attempt.gone + 1
                } else {
                    0
                };
                // Due volte di fila: una pagina può disegnare il modulo in ritardo.
                if attempt.gone < 2 {
                    return None;
                }
                let secret = self.tries.remove(&id)?.secret;
                self.offer(id, secret, true)
            }
            Event::Wipe(ticket) => {
                if self.copied.as_ref().is_some_and(|(t, _)| *t == ticket) {
                    self.close();
                }
                None
            }
            Event::Script(code) => Some(code),
        }
    }

    fn page(&mut self, id: u64, site: String, note: Note, host: &Host) -> Option<String> {
        if self.private || !self.on || !host.view(id).is_some() {
            return None;
        }
        match note {
            Note::Form { on: false } => Some(call("tab", &[json!(id), Value::Null])),
            Note::Form { on: true } => {
                // Un messaggio in ritardo della pagina precedente non conta.
                if host.site(id)? != site {
                    return None;
                }
                let logins = self.vault.read().ok()?.names(&site);
                Some(call(
                    "tab",
                    &[json!(id), json!({"site": site, "logins": logins})],
                ))
            }
            Note::Focus {
                x,
                top,
                bottom,
                fresh,
                max,
            } => {
                if !host.shown(id) || host.site(id)? != site {
                    return None;
                }
                let area = host.view(id)?.bounds().ok()?;
                let at: LogicalPosition<f64> = area.position.to_logical(host.scale);
                let size: LogicalSize<f64> = area.size.to_logical(host.scale);
                // A schermo intero la barra è nascosta e non può rispondere.
                if at.y < 1. {
                    return None;
                }
                let along = |start: f64, length: f64, part: u16| {
                    (start + length * f64::from(part) / 10_000.).round()
                };
                let logins = self.vault.read().ok()?.names(&site);
                Some(call(
                    "suggest",
                    &[
                        json!(id),
                        json!({"site": site, "logins": logins}),
                        json!({
                            "x": along(at.x, size.width, x),
                            "top": along(at.y, size.height, top),
                            "bottom": along(at.y, size.height, bottom),
                            "fresh": fresh,
                            "max": max,
                        }),
                    ],
                ))
            }
            Note::Leave => Some(call("leave", &[json!(id)])),
            Note::User { u } => {
                self.names.insert(id, (site, u, Instant::now()));
                None
            }
            Note::Submit { u, p } => {
                let data = self.vault.read().ok()?;
                let user = match self.names.get(&id) {
                    Some((from, name, at))
                        if u.is_empty() && *from == site && at.elapsed() < KEEP_OFFER =>
                    {
                        name.clone()
                    }
                    _ if u.trim().is_empty() => data.guess_user(&site),
                    _ => u.trim().to_owned(),
                };
                // Il nuovo invio sostituisce il precedente e ne ferma i controlli.
                self.tries.remove(&id);
                if !matches!(data.judge(&site, &user, &p), Verdict::New | Verdict::Update) {
                    return None;
                }
                let alive = Arc::new(());
                let watch = Arc::downgrade(&alive);
                let reply = host.proxy.clone();
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(POLL);
                        if watch.upgrade().is_none()
                            || reply.send_event(Msg::Passwords(Event::Check(id))).is_err()
                        {
                            return;
                        }
                    }
                });
                let secret = Secret {
                    site,
                    user,
                    password: p,
                };
                self.tries.insert(
                    id,
                    Attempt {
                        secret,
                        polls: 0,
                        gone: 0,
                        _alive: alive,
                    },
                );
                None
            }
        }
    }

    fn offer(&mut self, id: u64, secret: Secret, ask: bool) -> Option<String> {
        // Un'altra finestra può averla salvata nel frattempo.
        let data = self.vault.read().ok()?;
        let verdict = data.judge(&secret.site, &secret.user, &secret.password);
        if !matches!(verdict, Verdict::New | Verdict::Update) {
            return None;
        }
        let model = json!({
            "site": secret.site, "user": secret.user, "update": verdict == Verdict::Update,
        });
        self.offers.insert(id, (secret, Instant::now()));
        Some(call("ask", &[json!(id), model, json!(ask)]))
    }

    fn list(&self) -> String {
        if self.private {
            return call("list", &[json!({"private": true})]);
        }
        call("list", &[listing(&self.vault)])
    }

    pub fn command(&mut self, id: u64, raw: &str, host: &Host) -> Option<String> {
        let command: Command = serde_json::from_str(raw).ok()?;
        if self.private {
            return Some(self.list());
        }
        let vault = self.vault.clone();
        match command {
            Command::List => Some(self.list()),
            Command::Reveal { id } => Some(match self.secret(id) {
                Ok(password) => call("shown", &[json!(id), json!(password)]),
                Err(error) => outcome(Err(error)),
            }),
            Command::Copy { id } => {
                let result = self.secret(id).and_then(|password| {
                    let ticket = runtime::copy_secret(&password)
                        .map_err(|_| "Gli appunti non sono disponibili. Riprova.".to_owned())?;
                    self.copied = Some((ticket, password));
                    host.later(CLIPBOARD, Event::Wipe(ticket));
                    Ok("Password copiata. Gli appunti si svuotano tra 30 secondi.".to_owned())
                });
                Some(outcome(result))
            }
            Command::Save {
                id,
                site,
                user,
                password,
            } => {
                let result = save(&vault, id, &site, user.trim(), &password);
                let done = result.is_ok();
                let reply = call("saved", &[json!(result.err())]);
                Some(if done { reply + &self.list() } else { reply })
            }
            Command::Delete { id } => {
                let result = vault.edit(|data| {
                    data.logins.retain(|l| l.id != id);
                    Ok("Password eliminata.".to_owned())
                });
                Some(outcome(result) + &self.list())
            }
            Command::Allow { site } => {
                let result = vault.edit(|data| {
                    data.never.retain(|n| *n != site);
                    Ok("Aegis tornerà a chiedere per questo sito.".to_owned())
                });
                Some(outcome(result) + &self.list())
            }
            Command::Generate { length, symbols } => Some(match generate(length, symbols) {
                Ok(password) => call("generated", &[json!(password)]),
                Err(error) => outcome(Err(error)),
            }),
            Command::Import => file_job(vault, host.proxy, pick_import, import_file),
            Command::Export => file_job(vault, host.proxy, pick_export, export_file),
            Command::Reset => Some(match vault.set_aside() {
                Ok(()) => self.list(),
                Err(error) => outcome(Err(error)),
            }),
            Command::Fill { id: login } => {
                let site = host.site(id).filter(|_| host.shown(id))?;
                let data = match vault.read() {
                    Ok(data) => data,
                    Err(error) => return Some(outcome(Err(error))),
                };
                let found = data
                    .logins
                    .iter()
                    .find(|l| l.id == login && l.site == site)?;
                let script = fill_script(&site, &found.user, &found.password, false);
                fill(host.view(id)?, host.proxy, id, &script);
                None
            }
            Command::Fresh { length } => {
                let site = host.site(id).filter(|_| host.shown(id))?;
                let password = match generate(length, true) {
                    Ok(password) => password,
                    Err(error) => return Some(outcome(Err(error))),
                };
                fill(
                    host.view(id)?,
                    host.proxy,
                    id,
                    &fill_script(&site, "", &password, true),
                );
                // Si può salvare da subito, anche se l'invio non viene riconosciuto.
                let secret = Secret {
                    site,
                    user: String::new(),
                    password,
                };
                self.offer(id, secret, false)
            }
            Command::Keep => {
                let Some((secret, _)) = self.offers.remove(&id) else {
                    return Some(call(
                        "kept",
                        &[json!(id), json!("La richiesta è scaduta: accedi di nuovo.")],
                    ));
                };
                let result =
                    vault.edit(|data| data.store(&secret.site, &secret.user, &secret.password));
                let error = result.err();
                if error.is_some() {
                    // La password resta disponibile per un altro tentativo.
                    self.offers.insert(id, (secret, Instant::now()));
                }
                Some(call("kept", &[json!(id), json!(error)]))
            }
            Command::Never => {
                let (secret, _) = self.offers.remove(&id)?;
                let result = vault.edit(|data| {
                    if !data.never.contains(&secret.site) {
                        if data.never.len() >= MAX_NEVER {
                            return Err("L’elenco delle eccezioni è pieno.".to_owned());
                        }
                        data.never.push(secret.site);
                    }
                    Ok(())
                });
                Some(call("kept", &[json!(id), json!(result.err())]))
            }
            Command::Later => {
                self.offers.remove(&id);
                None
            }
        }
    }

    fn secret(&self, id: u64) -> Result<String, String> {
        let data = self.vault.read()?;
        let found = data.logins.into_iter().find(|l| l.id == id);
        found
            .map(|l| l.password)
            .ok_or_else(|| "Questa password non c’è più.".to_owned())
    }
}

/// Elenco per la pagina di gestione, senza le password.
fn listing(vault: &Vault) -> Value {
    match vault.read() {
        Ok(mut data) => {
            data.logins.sort_by(|a, b| {
                let host = |l: &Login| l.site.split("://").nth(1).map(str::to_owned);
                (host(a), &a.user).cmp(&(host(b), &b.user))
            });
            data.never.sort();
            let logins: Vec<Value> = data
                .logins
                .iter()
                .map(|l| json!({"id": l.id, "site": l.site, "user": l.user, "updated": l.updated}))
                .collect();
            json!({"logins": logins, "never": data.never})
        }
        Err(error) => json!({"error": error}),
    }
}

fn save(
    vault: &Vault,
    id: Option<u64>,
    site: &str,
    user: &str,
    password: &str,
) -> Result<(), String> {
    let site =
        typed_origin(site).ok_or("Inserisci un sito HTTPS valido, per esempio example.org.")?;
    if !valid_user(user) {
        return Err("Il nome utente non è valido.".to_owned());
    }
    let keep = id.is_some() && password.is_empty();
    if !keep && !valid_secret(password) {
        return Err("Inserisci una password di massimo 1024 caratteri.".to_owned());
    }
    vault.edit(|data| {
        let twin = |l: &Login| l.site == site && l.user == user && Some(l.id) != id;
        if data.logins.iter().any(twin) {
            return Err("C’è già una password per questo sito e nome utente.".to_owned());
        }
        let Some(id) = id else {
            return data.store(&site, user, password);
        };
        let login = data
            .logins
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or("Questa password non c’è più.")?;
        login.site = site;
        login.user = user.to_owned();
        if !keep {
            login.password = password.to_owned();
        }
        login.updated = now();
        Ok(())
    })
}

/// Su Windows la finestra di scelta vive in un thread suo; altrove serve quello
/// principale. Il risultato arriva sempre con l'elenco aggiornato.
fn file_job(
    vault: Vault,
    proxy: &EventLoopProxy<Msg>,
    pick: fn() -> Option<PathBuf>,
    run: fn(&Vault, &Path) -> Result<String, String>,
) -> Option<String> {
    let job = move || {
        let path = pick()?;
        Some(outcome(run(&vault, &path)) + &call("list", &[listing(&vault)]))
    };
    if !cfg!(windows) {
        return job();
    }
    let reply = proxy.clone();
    std::thread::spawn(move || {
        if let Some(code) = job() {
            let _ = reply.send_event(Msg::Passwords(Event::Script(code)));
        }
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://example.org";

    fn vault() -> (tempfile::TempDir, Vault) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().to_owned();
        (temp, Vault { dir })
    }

    #[test]
    fn vault_round_trip_leaves_no_plain_text() {
        let (_temp, vault) = vault();
        assert!(vault.read().unwrap().logins.is_empty());
        let add = |user: &str, password: &str| {
            vault.edit(|d| d.store(SITE, user, password)).unwrap();
            fs::read(vault.dir.join(FILE)).unwrap()
        };
        let first = add("giulia-utente", "Sègretissima, \"1\"");
        let second = add("altro", "x");
        for text in ["giulia-utente", "retissima", "example.org"] {
            let clear = |file: &[u8]| file.windows(text.len()).any(|w| w == text.as_bytes());
            assert!(!clear(&first) && !clear(&second), "{text}");
        }
        let data = vault.read().unwrap();
        assert_eq!(data.logins.len(), 2);
        assert_eq!(data.logins[0].password, "Sègretissima, \"1\"");
        // Stesso contenuto, nonce diverso.
        let (_, key) = vault.load().unwrap();
        let key = key.unwrap();
        assert_ne!(seal(&key, &data).unwrap(), seal(&key, &data).unwrap());
        // L'elenco per la barra non contiene password.
        let shown = listing(&vault).to_string();
        assert!(shown.contains("giulia-utente") && !shown.contains("retissima"));
    }

    #[test]
    fn altered_vault_is_refused_and_never_overwritten() {
        let (_temp, vault) = vault();
        vault.edit(|d| d.store(SITE, "a", "b")).unwrap();
        let path = vault.dir.join(FILE);
        let good = fs::read(&path).unwrap();
        let mut bad: Vec<Vec<u8>> = (0..good.len())
            .step_by(7)
            .chain([0, 5, 6, good.len() - 1])
            .map(|i| {
                let mut copy = good.clone();
                copy[i] ^= 1;
                copy
            })
            .collect();
        bad.extend([vec![], good[..good.len() - 1].to_vec(), good[..6].to_vec()]);
        for file in bad {
            fs::write(&path, &file).unwrap();
            assert!(vault.read().is_err());
            assert!(vault.edit(|d| d.store(SITE, "c", "d")).is_err());
            assert_eq!(fs::read(&path).unwrap(), file);
        }
        vault.set_aside().unwrap();
        assert!(vault.read().unwrap().logins.is_empty());
        let kept = fs::read_dir(&vault.dir).unwrap().flatten();
        assert!(kept.map(|e| e.file_name()).any(|n| {
            let name = n.to_string_lossy().into_owned();
            name.starts_with(FILE) && name.ends_with(".old")
        }));
        // Un archivio sano non viene mai messo da parte.
        fs::write(&path, &good).unwrap();
        vault.set_aside().unwrap();
        assert_eq!(vault.read().unwrap().logins.len(), 1);
    }

    #[test]
    fn windows_writing_together_lose_nothing() {
        let (_temp, vault) = vault();
        std::thread::scope(|scope| {
            for writer in 0..6 {
                let vault = &vault;
                scope.spawn(move || {
                    for n in 0..5 {
                        let user = format!("{writer}-{n}");
                        vault.edit(|d| d.store(SITE, &user, "p")).unwrap();
                    }
                });
            }
        });
        let data = vault.read().unwrap();
        assert_eq!(data.logins.len(), 30);
        let ids: std::collections::HashSet<u64> = data.logins.iter().map(|l| l.id).collect();
        assert_eq!(ids.len(), 30);
    }

    #[test]
    fn reading_never_makes_a_change_fail() {
        let (_temp, vault) = vault();
        vault.edit(|d| d.store(SITE, "a", "0")).unwrap();
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        assert_eq!(vault.read().unwrap().logins.len(), 1);
                    }
                });
            }
            let results: Vec<_> = (0..60)
                .map(|n| vault.edit(|d| d.store(SITE, "a", &n.to_string())))
                .collect();
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            let errors: Vec<_> = results.into_iter().filter_map(Result::err).collect();
            assert!(errors.is_empty(), "{} errori: {}", errors.len(), errors[0]);
        });
        assert_eq!(vault.read().unwrap().logins[0].password, "59");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            let info = fs::metadata(vault.dir.join(FILE)).unwrap();
            assert_eq!(info.file_attributes() & 0x100, 0, "segnato temporaneo");
        }
    }

    #[test]
    fn sites_match_by_exact_origin() {
        for (raw, site) in [
            ("https://Example.org/login?x=1#y", Some(SITE)),
            ("https://example.org:443/", Some(SITE)),
            (
                "https://example.org:8443/",
                Some("https://example.org:8443"),
            ),
            ("https://www.example.org/", Some("https://www.example.org")),
            (
                "https://example.org.evil.test/",
                Some("https://example.org.evil.test"),
            ),
            ("http://localhost:3000/a", Some("http://localhost:3000")),
            ("http://example.org/", None),
            ("http://localhost.evil.test/", None),
            ("http://127.0.0.1/", None),
            ("android://hash@com.app/", None),
            ("file:///c:/a.html", None),
            ("about:blank", None),
            ("", None),
        ] {
            assert_eq!(origin(raw).as_deref(), site, "{raw}");
        }
        assert_eq!(typed_origin(" example.org ").as_deref(), Some(SITE));
        assert_eq!(typed_origin("http://example.org"), None);
        let mut data = Data::default();
        data.store(SITE, "a", "b").unwrap();
        assert_eq!(data.names(SITE).len(), 1);
        for other in ["https://www.example.org", "https://example.org:8443"] {
            assert!(data.names(other).is_empty());
        }
    }

    #[test]
    fn saving_asks_only_when_something_changed() {
        let mut data = Data::default();
        assert_eq!(data.judge(SITE, "a", "1"), Verdict::New);
        data.store(SITE, "a", "1").unwrap();
        assert_eq!(data.judge(SITE, "a", "1"), Verdict::Known);
        assert_eq!(data.judge(SITE, "a", "2"), Verdict::Update);
        assert_eq!(data.judge(SITE, "b", "1"), Verdict::New);
        assert_eq!(data.guess_user(SITE), "a");
        // Una password generata non sostituisce quella dell'account esistente.
        assert_eq!(data.judge(SITE, "", "nuova"), Verdict::New);
        data.store(SITE, "", "nuova").unwrap();
        assert_eq!(data.guess_user(SITE), "");
        // Quando si conosce il nome utente la stessa voce viene completata.
        data.store(SITE, "b", "nuova").unwrap();
        assert_eq!(data.logins.len(), 2);
        assert_eq!(data.logins[1].user, "b");
        data.never.push(SITE.to_owned());
        assert_eq!(data.judge(SITE, "z", "1"), Verdict::Excluded);
    }

    #[test]
    fn manual_edits_are_checked() {
        let (_temp, vault) = vault();
        save(&vault, None, "example.org", "a", "1").unwrap();
        save(&vault, None, "example.org", "b", "2").unwrap();
        assert!(save(&vault, None, "example.org", "a", "9").is_err());
        assert!(save(&vault, Some(2), "example.org", "a", "").is_err());
        assert!(save(&vault, None, "example.org", "c", "").is_err());
        assert!(save(&vault, None, "http://example.org", "c", "1").is_err());
        assert!(save(&vault, Some(99), "example.org", "c", "1").is_err());
        save(&vault, Some(2), "example.net", "c", "").unwrap();
        let data = vault.read().unwrap();
        assert_eq!(data.logins[0].password, "1");
        let moved = &data.logins[1];
        assert_eq!(
            (
                moved.site.as_str(),
                moved.user.as_str(),
                moved.password.as_str()
            ),
            ("https://example.net", "c", "2")
        );
    }

    #[test]
    fn csv_handles_quotes_and_line_breaks() {
        let rows =
            parse_csv("\u{feff}a,b\r\n\"x,1\",\"dice \"\"ciao\"\"\r\nfine\"\n\n,\n").unwrap();
        assert_eq!(
            rows,
            [
                vec!["a", "b"],
                vec!["x,1", "dice \"ciao\"\r\nfine"],
                vec!["", ""]
            ]
        );
        assert_eq!(parse_csv("a;b\n1;2,3").unwrap()[1], ["1", "2,3"]);
        assert_eq!(parse_csv("a,b\n1,\"\"").unwrap()[1], ["1", ""]);
        assert!(parse_csv("a,b\n\"aperto").is_err());
        assert!(parse_csv("").unwrap().is_empty());
    }

    #[test]
    fn csv_from_browsers_is_imported_once() {
        let chrome = "name,url,username,password,note\r\n\
            example.org,https://example.org/login,anna,\"a,\"\"b\"\"\",promemoria\r\n\
            app,android://x@com.app/,anna,p,\r\n\
            vecchio,http://example.com/,anna,p,\r\n\
            vuota,https://example.com/,anna,,\r\n";
        let firefox = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\"\n\
            \"https://example.org\",\"anna\",\"altra\",,\"https://example.org\"\n\
            \"https://example.net\",\"\",\"solo\",,\"\"\n";
        let mut data = Data::default();
        let first = import_csv(&mut data, chrome).unwrap();
        assert_eq!((first.added, first.skipped, first.notes), (1, 3, 1));
        assert_eq!(data.logins[0].password, "a,\"b\"");
        assert_eq!(import_csv(&mut data, chrome).unwrap().known, 1);
        let second = import_csv(&mut data, firefox).unwrap();
        assert_eq!((second.added, second.different), (1, 1));
        assert_eq!(data.logins[0].password, "a,\"b\"");
        assert!(import_csv(&mut data, "nome,cognome\na,b").is_err());
        assert!(import_csv(&mut data, "").is_err());
        // L'esportazione si rilegge uguale.
        let mut copy = Data::default();
        assert_eq!(import_csv(&mut copy, &export_csv(&data)).unwrap().added, 2);
        for (a, b) in data.logins.iter().zip(&copy.logins) {
            assert_eq!(
                (&a.site, &a.user, &a.password),
                (&b.site, &b.user, &b.password)
            );
        }
    }

    #[test]
    fn large_vaults_stay_within_limits() {
        let (_temp, vault) = vault();
        let mut text = String::from("url,username,password\n");
        for n in 0..MAX_LOGINS {
            text.push_str(&format!("https://s{n}.example.org,utente,password-{n}\n"));
        }
        vault.edit(|d| import_csv(d, &text).map(drop)).unwrap();
        assert_eq!(vault.read().unwrap().logins.len(), MAX_LOGINS);
        assert!(vault.edit(|d| d.store(SITE, "a", "b")).is_err());
        let more = "url,username,password\nhttps://example.org,a,b\n";
        assert!(vault.edit(|d| import_csv(d, more)).is_err());
        assert_eq!(vault.read().unwrap().logins.len(), MAX_LOGINS);
    }

    #[test]
    fn page_messages_are_validated() {
        Passwords::new(Path::new("."), false);
        let token = TOKEN.get().unwrap();
        assert_eq!(token.len(), 32);
        assert!(page_script().contains(token) && !page_script().contains("__TOKEN__"));
        let ask = |source: &str, note: &str| {
            message(1, &Gate::default(), &format!("pwd:{token}:{note}"), source)
        };
        let good = r#"{"t":"submit","u":"a","p":"b"}"#;
        let Some(Event::Page(1, site, Note::Submit { u, p })) = ask("https://example.org/x", good)
        else {
            panic!("messaggio valido rifiutato");
        };
        assert_eq!((site.as_str(), u.as_str(), p.as_str()), (SITE, "a", "b"));
        assert!(ask("http://example.org/", good).is_none());
        assert!(ask("about:blank", good).is_none());
        let long = |n| format!(r#"{{"t":"submit","u":"a","p":"{}"}}"#, "x".repeat(n));
        assert!(ask(SITE, &long(MAX_SECRET)).is_some());
        for note in [
            long(MAX_SECRET + 1),
            long(MAX_MESSAGE),
            r#"{"t":"submit","u":"a","p":""}"#.into(),
            r#"{"t":"submit","u":"a\nb","p":"c"}"#.into(),
            r#"{"t":"submit","u":"a"}"#.into(),
            r#"{"t":"focus","x":10001,"top":0,"bottom":0,"fresh":false,"max":20}"#.into(),
            r#"{"t":"fill","id":1}"#.into(),
            "[]".into(),
            String::new(),
        ] {
            assert!(ask(SITE, &note).is_none(), "{note:.60}");
        }
        for body in [
            good.to_owned(),
            format!("pwd:{good}"),
            format!("pwd:{}:{good}", "0".repeat(32)),
        ] {
            assert!(message(1, &Gate::default(), &body, SITE).is_none());
        }
        let gate = Gate::default();
        let real = format!("pwd:{token}:{good}");
        for _ in 0..100 {
            assert!(message(1, &gate, "pwd:falso:{}", SITE).is_none());
        }
        assert!(message(1, &gate, &real, SITE).is_some());
    }

    #[test]
    fn noisy_pages_are_slowed_down() {
        let gate = Gate::default();
        let start = Instant::now();
        assert_eq!((0..100).filter(|_| gate.pass(start)).count(), 30);
        assert!(!gate.pass(start + Duration::from_secs(9)));
        assert!(gate.pass(start + Duration::from_secs(11)));
    }

    #[test]
    fn generated_passwords_use_every_class() {
        for (length, symbols, expected) in [(8, true, 8), (20, false, 20), (500, true, 64)] {
            let a = generate(length, symbols).unwrap();
            assert_eq!(a.len(), expected);
            assert_ne!(a, generate(length, symbols).unwrap());
            for class in [LOWER, UPPER, DIGITS] {
                assert!(a.bytes().any(|b| class.contains(&b)));
            }
            assert_eq!(a.bytes().any(|b| SYMBOLS.contains(&b)), symbols);
        }
    }

    #[test]
    fn filled_values_stay_inside_their_strings() {
        let code = fill_script(SITE, "a\"b", "\\\");alert(1)//\u{2028}\n", false);
        assert!(code.starts_with("(()=>{'use strict';"));
        assert!(code.contains(r#"location.origin!=="https://example.org""#));
        assert!(code.contains(r#""a\"b""#));
        assert!(code.contains(r#""\\\");alert(1)//"#));
        assert!(!code.contains('\n'));
    }
}
