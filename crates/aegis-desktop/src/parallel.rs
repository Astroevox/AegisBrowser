//! Download a più connessioni, come i gestori di download.
//!
//! Ogni download http e https chiede prima al server il primo byte con
//! `Range`. Se risponde 206 con la dimensione intera, il file si divide in
//! parti scaricate in parallelo; quando una connessione finisce, prende metà
//! della parte più lunga ancora da scaricare. Altrimenti il download torna al
//! motore, che lo fa con una sola connessione come prima.
use crate::files::replace;
use reqwest::{
    StatusCode,
    blocking::{Client, Response},
    header::{self, HeaderMap, HeaderValue},
};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const DEFAULT: u32 = 8;
pub const CHOICES: [u32; 7] = [1, 2, 4, 8, 16, 24, 32];
const FILE_NAME: &str = "download-connections";
/// Sotto questa misura per connessione dividere non conviene.
const MIN_PART: u64 = 1024 * 1024;
const CHUNK: usize = 64 * 1024;
const RETRIES: u32 = 5;

pub fn load(settings: &Path) -> u32 {
    fs::read_to_string(settings.join(FILE_NAME))
        .ok()
        .and_then(|raw| raw.trim().parse().ok())
        .filter(|n| CHOICES.contains(n))
        .unwrap_or(DEFAULT)
}

pub fn save(settings: &Path, connections: u32) -> io::Result<()> {
    if !CHOICES.contains(&connections) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    replace(
        &settings.join(FILE_NAME),
        connections.to_string().as_bytes(),
    )
}

/// Ciò che serve per ripetere la richiesta della pagina.
#[derive(Clone, Debug)]
pub struct Request {
    pub uri: String,
    pub cookie: String,
    pub referer: String,
    pub agent: String,
}

/// Risposta del server alla prova: si può dividere.
#[derive(Debug)]
pub struct Plan {
    /// Indirizzo finale, dopo i reindirizzamenti.
    url: reqwest::Url,
    headers: HeaderMap,
    pub total: u64,
    /// ETag o Last-Modified: le parti devono venire dallo stesso file.
    validator: Option<HeaderValue>,
    pub connections: u32,
}

pub fn client() -> reqwest::Result<Client> {
    let builder = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        // Nel client bloccante vale per le intestazioni e per ogni lettura.
        .timeout(Duration::from_secs(30));
    // Solo la build di prova accetta il certificato del server locale dei test.
    #[cfg(feature = "qa")]
    let builder = match std::env::var_os("AEGIS_QA_CA").and_then(|p| fs::read(p).ok()) {
        Some(pem) => builder.add_root_certificate(reqwest::Certificate::from_pem(&pem)?),
        None => builder,
    };
    builder.build()
}

fn headers(request: &Request, same_host: bool) -> HeaderMap {
    let mut map = HeaderMap::new();
    let mut put = |name, value: &str| {
        if !value.is_empty()
            && let Ok(value) = HeaderValue::from_str(value)
        {
            map.insert(name, value);
        }
    };
    put(header::USER_AGENT, &request.agent);
    put(header::REFERER, &request.referer);
    // Un reindirizzamento verso un altro sito non riceve i cookie della pagina.
    if same_host {
        put(header::COOKIE, &request.cookie);
    }
    put(header::ACCEPT_ENCODING, "identity");
    map
}

/// `bytes 0-0/12345` → 12345.
fn content_range(response: &Response) -> Option<(u64, u64)> {
    let raw = response
        .headers()
        .get(header::CONTENT_RANGE)?
        .to_str()
        .ok()?;
    let (range, total) = raw.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()?))
}

/// Chiede il primo byte. `None`: niente parti, scarica il motore.
pub fn probe(client: &Client, request: &Request, expected: i64, wanted: u32) -> Option<Plan> {
    if wanted < 2 {
        return None;
    }
    let original = reqwest::Url::parse(&request.uri).ok()?;
    let response = client
        .get(original.clone())
        .headers(headers(request, true))
        .header(header::RANGE, "bytes=0-0")
        // Il download è fermo finché non si decide: un server lento lo lascia al motore.
        .timeout(Duration::from_secs(10))
        .send()
        .ok()?;
    if response.status() != StatusCode::PARTIAL_CONTENT {
        return None;
    }
    let encoded = response
        .headers()
        .get(header::CONTENT_ENCODING)
        .is_some_and(|v| v.as_bytes() != b"identity");
    let (start, total) = content_range(&response)?;
    // Il motore ha già visto la risposta vera: deve essere lo stesso file.
    if encoded || start != 0 || total == 0 || (expected > 0 && expected as u64 != total) {
        return None;
    }
    let connections = (total / MIN_PART).min(wanted as u64) as u32;
    if connections < 2 {
        return None;
    }
    let validator = [header::ETAG, header::LAST_MODIFIED]
        .into_iter()
        .find_map(|name| response.headers().get(name))
        // Un ETag debole non garantisce gli stessi byte.
        .filter(|v| !v.as_bytes().starts_with(b"W/"))
        .cloned();
    let url = response.url().clone();
    let same_host = url.host_str() == original.host_str();
    Some(Plan {
        headers: headers(request, same_host),
        url,
        total,
        validator,
        connections,
    })
}

/// Avanzamento visto dalla barra.
pub struct Progress {
    pub path: PathBuf,
    pub received: u64,
    pub total: u64,
    pub state: State,
    pub connections: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// Una parte: `pos` è il primo byte non ancora preso, `end` il primo escluso.
/// `busy`: una connessione ci sta lavorando.
#[derive(Clone, Copy, Debug)]
struct Part {
    pos: u64,
    end: u64,
    busy: bool,
}

/// Nomi già promessi a download in corso, anche se il file non esiste ancora.
static RESERVED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn free_name(wanted: &Path) -> Option<PathBuf> {
    let dir = wanted.parent()?;
    let name = wanted.file_name()?.to_string_lossy().into_owned();
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name.as_str(), String::new()),
    };
    let mut reserved = RESERVED.lock().ok()?;
    let reserved = reserved.get_or_insert_with(HashSet::new);
    let path = std::iter::once(dir.join(&name))
        .chain((1..1000).map(|n| dir.join(format!("{stem} ({n}){extension}"))))
        .find(|p| !p.exists() && !reserved.contains(p))?;
    reserved.insert(path.clone());
    Some(path)
}

fn release(path: &Path) {
    if let Ok(mut reserved) = RESERVED.lock()
        && let Some(set) = reserved.as_mut()
    {
        set.remove(path);
    }
}

/// Il nome finale che il download userà, già riservato.
pub fn destination(wanted: &Path) -> Option<PathBuf> {
    free_name(wanted)
}

struct Shared {
    plan: Plan,
    parts: Mutex<Vec<Part>>,
    received: AtomicU64,
    cancel: Arc<AtomicBool>,
    failed: AtomicBool,
    /// Connessioni ancora aperte: il server può rifiutarne alcune.
    active: AtomicU32,
    temp: PathBuf,
}

/// Divide in parti uguali; l'ultima prende il resto.
fn split(total: u64, count: u32) -> Vec<Part> {
    let size = total / count as u64;
    (0..count as u64)
        .map(|i| Part {
            pos: i * size,
            end: if i + 1 == count as u64 {
                total
            } else {
                (i + 1) * size
            },
            busy: true,
        })
        .collect()
}

/// Lavoro per una connessione libera: prima una parte rimasta senza
/// connessione, altrimenti la seconda metà della parte più lunga.
fn steal(parts: &mut Vec<Part>) -> Option<usize> {
    if let Some(index) = parts.iter().position(|p| !p.busy && p.pos < p.end) {
        parts[index].busy = true;
        return Some(index);
    }
    let (index, part) = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| p.busy)
        .max_by_key(|(_, p)| p.end - p.pos)?;
    let left = part.end - part.pos;
    if left < 2 * MIN_PART {
        return None;
    }
    let middle = part.pos + left / 2;
    let end = part.end;
    parts[index].end = middle;
    parts.push(Part {
        pos: middle,
        end,
        busy: true,
    });
    Some(parts.len() - 1)
}

/// Prende i prossimi byte della parte: chi divide la parte non li tocca più.
/// Restituisce dove scrivere e quanti byte tenere.
fn claim(shared: &Shared, index: usize, wanted: usize) -> Option<(u64, usize)> {
    let mut parts = shared.parts.lock().ok()?;
    let part = &mut parts[index];
    let take = (part.end - part.pos).min(wanted as u64);
    if take == 0 {
        return None;
    }
    let at = part.pos;
    part.pos += take;
    Some((at, take as usize))
}

fn left(shared: &Shared, index: usize) -> (u64, u64) {
    let parts = shared.parts.lock().unwrap_or_else(|e| e.into_inner());
    (parts[index].pos, parts[index].end)
}

/// Come è finita una parte.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Done,
    /// Il server non vuole un'altra connessione o non risponde: la parte resta
    /// alle altre connessioni.
    Refused,
    Stopped,
}

/// Scarica una parte fino alla fine, riprovando dal punto raggiunto.
/// Una connessione che non è l'ultima rinuncia subito a un rifiuto del server.
fn fetch(client: &Client, shared: &Shared, file: &mut File, index: usize) -> Outcome {
    let mut attempts = 0;
    let mut buffer = vec![0; CHUNK];
    loop {
        let (pos, end) = left(shared, index);
        if pos >= end {
            return Outcome::Done;
        }
        if shared.cancel.load(Ordering::Relaxed) || shared.failed.load(Ordering::Relaxed) {
            return Outcome::Stopped;
        }
        let mut request = client
            .get(shared.plan.url.clone())
            .headers(shared.plan.headers.clone())
            .header(header::RANGE, format!("bytes={pos}-{}", end - 1));
        if let Some(validator) = &shared.plan.validator {
            request = request.header(header::IF_RANGE, validator.clone());
        }
        let mut progressed = false;
        let alone = shared.active.load(Ordering::Relaxed) <= 1;
        match request.send() {
            Ok(response)
                if response.status() == StatusCode::PARTIAL_CONTENT
                    && content_range(&response).map(|r| r.0) == Some(pos) =>
            {
                let mut response = response;
                loop {
                    if shared.cancel.load(Ordering::Relaxed) {
                        return Outcome::Stopped;
                    }
                    let (pos, end) = left(shared, index);
                    if pos >= end {
                        return Outcome::Done;
                    }
                    let room = (end - pos).min(CHUNK as u64) as usize;
                    let read = match response.read(&mut buffer[..room]) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => read,
                    };
                    // La parte può essersi accorciata mentre leggevamo.
                    let Some((at, keep)) = claim(shared, index, read) else {
                        return Outcome::Done;
                    };
                    let written = file
                        .seek(SeekFrom::Start(at))
                        .and_then(|_| file.write_all(&buffer[..keep]));
                    if written.is_err() {
                        shared.failed.store(true, Ordering::Relaxed);
                        return Outcome::Stopped;
                    }
                    shared.received.fetch_add(keep as u64, Ordering::Relaxed);
                    progressed = true;
                }
            }
            // 403, 429, 503 o un 200 intero: troppe connessioni per questo server.
            Ok(_) if !alone => return Outcome::Refused,
            // Anche l'ultima connessione riceve un 4xx: il link non vale più.
            Ok(response) if response.status().is_client_error() && attempts >= 1 => {
                return Outcome::Refused;
            }
            _ => {}
        }
        attempts = if progressed { 0 } else { attempts + 1 };
        if attempts >= RETRIES {
            return Outcome::Refused;
        }
        thread::sleep(Duration::from_millis(500 * attempts as u64 + 200));
    }
}

fn worker(client: Client, shared: Arc<Shared>, first: usize) {
    let Ok(mut file) = OpenOptions::new().write(true).open(&shared.temp) else {
        // Senza file la parte passa alle altre connessioni.
        if let Ok(mut parts) = shared.parts.lock() {
            parts[first].busy = false;
        }
        shared.active.fetch_sub(1, Ordering::Relaxed);
        return;
    };
    let mut index = first;
    loop {
        let outcome = fetch(&client, &shared, &mut file, index);
        let mut parts = shared.parts.lock().unwrap_or_else(|e| e.into_inner());
        parts[index].busy = false;
        let next = (outcome == Outcome::Done)
            .then(|| steal(&mut parts))
            .flatten();
        match next {
            Some(next) => index = next,
            None => {
                // Chi esce lo dice sotto il lucchetto: nessuna parte resta orfana
                // mentre un'altra connessione decide se fermarsi.
                shared.active.fetch_sub(1, Ordering::Relaxed);
                return;
            }
        }
    }
}

/// Origine del file per Windows: chi lo apre vede l'avviso dei file scaricati.
fn mark_of_the_web(path: &Path, request: &Request) {
    let mut zone = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    let clean = |u: &str| !u.is_empty() && !u.contains(['\r', '\n']);
    if clean(&request.referer) {
        zone.push_str(&format!("ReferrerUrl={}\r\n", request.referer));
    }
    if clean(&request.uri) {
        zone.push_str(&format!("HostUrl={}\r\n", request.uri));
    }
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = fs::write(stream, zone);
}

/// Scarica `plan` in `path`, che deve venire da [`destination`].
/// `report` riceve l'avanzamento ogni mezzo secondo e lo stato finale.
pub fn run(
    client: Client,
    plan: Plan,
    request: Request,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    report: impl Fn(Progress),
) {
    let total = plan.total;
    let connections = plan.connections;
    let temp = {
        let mut name = path.as_os_str().to_owned();
        name.push(".aegis-part");
        PathBuf::from(name)
    };
    let send = |received, state, connections| {
        report(Progress {
            path: path.clone(),
            received,
            total,
            state,
            connections,
        })
    };
    let prepared = File::create(&temp).and_then(|file| {
        // Senza file sparso Windows riempirebbe di zeri tutto ciò che precede
        // la parte più lontana prima di poterla scrivere.
        let _ = crate::runtime::sparse(&file, true);
        file.set_len(total)
    });
    if prepared.is_err() {
        let _ = fs::remove_file(&temp);
        release(&path);
        send(0, State::Failed, connections);
        return;
    }
    let shared = Arc::new(Shared {
        parts: Mutex::new(split(total, connections)),
        plan,
        received: AtomicU64::new(0),
        cancel,
        failed: AtomicBool::new(false),
        active: AtomicU32::new(connections),
        temp: temp.clone(),
    });
    let workers: Vec<_> = (0..connections as usize)
        .map(|index| {
            let (client, shared) = (client.clone(), shared.clone());
            thread::spawn(move || worker(client, shared, index))
        })
        .collect();
    let mut last = Instant::now();
    let active = || shared.active.load(Ordering::Relaxed).max(1);
    while !workers.iter().all(|w| w.is_finished()) {
        thread::sleep(Duration::from_millis(100));
        if last.elapsed() >= Duration::from_millis(500) {
            last = Instant::now();
            send(
                shared.received.load(Ordering::Relaxed),
                State::Running,
                active(),
            );
        }
    }
    for worker in workers {
        let _ = worker.join();
    }
    // Tutte rifiutate insieme: si riprova una volta con una connessione sola.
    let orphan = shared.parts.lock().ok().and_then(|mut parts| {
        let index = parts.iter().position(|p| p.pos < p.end)?;
        parts[index].busy = true;
        Some(index)
    });
    if let Some(index) = orphan
        && !shared.cancel.load(Ordering::Relaxed)
        && !shared.failed.load(Ordering::Relaxed)
    {
        shared.active.store(1, Ordering::Relaxed);
        let (client, worker_shared) = (client.clone(), shared.clone());
        let single = thread::spawn(move || worker(client, worker_shared, index));
        while !single.is_finished() {
            thread::sleep(Duration::from_millis(100));
            if last.elapsed() >= Duration::from_millis(500) {
                last = Instant::now();
                send(shared.received.load(Ordering::Relaxed), State::Running, 1);
            }
        }
        let _ = single.join();
    }
    let received = shared.received.load(Ordering::Relaxed);
    let complete = !shared.failed.load(Ordering::Relaxed)
        && received == total
        && shared
            .parts
            .lock()
            .is_ok_and(|parts| parts.iter().all(|p| p.pos >= p.end));
    // Byte tutti arrivati: scrittura su disco e cambio di nome possono durare.
    if complete {
        send(received, State::Running, 0);
    }
    let state = if shared.cancel.load(Ordering::Relaxed) {
        State::Cancelled
    } else if complete {
        let finished = OpenOptions::new().write(true).open(&temp).and_then(|file| {
            let _ = crate::runtime::sparse(&file, false);
            file.sync_all()
        });
        if finished.and_then(|_| fs::rename(&temp, &path)).is_ok() {
            mark_of_the_web(&path, &request);
            State::Done
        } else {
            State::Failed
        }
    } else {
        State::Failed
    };
    if state != State::Done {
        let _ = fs::remove_file(&temp);
    }
    release(&path);
    send(received, state, connections);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::{TcpListener, TcpStream},
        sync::atomic::AtomicUsize,
    };

    /// Server di prova: `ranges` decide se rispetta `Range`.
    struct Server {
        url: String,
        body: Arc<Vec<u8>>,
        /// Richieste con Range diverse dalla prova del primo byte.
        parts: Arc<AtomicUsize>,
        /// Massimo di connessioni aperte insieme.
        peak: Arc<AtomicUsize>,
    }

    fn serve(
        stream: TcpStream,
        body: &[u8],
        ranges: bool,
        limit: usize,
        parts: &AtomicUsize,
        open: &AtomicUsize,
        peak: &AtomicUsize,
    ) {
        let now = open.fetch_add(1, Ordering::SeqCst) + 1;
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut range = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                let (a, b) = value.trim().split_once('-').unwrap();
                range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
            }
        }
        let mut stream = stream;
        let head = match range.filter(|_| ranges) {
            Some((a, b)) => {
                // Come i server che limitano le connessioni per indirizzo.
                if (a, b) != (0, 0) && now > limit {
                    let _ = stream.write_all(
                        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    open.fetch_sub(1, Ordering::SeqCst);
                    return;
                }
                peak.fetch_max(now, Ordering::SeqCst);
                if (a, b) != (0, 0) {
                    parts.fetch_add(1, Ordering::SeqCst);
                }
                // Lento apposta: le connessioni devono sovrapporsi.
                thread::sleep(Duration::from_millis(150));
                let slice = &body[a..=b];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{b}/{}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                    slice.len(),
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(slice);
                open.fetch_sub(1, Ordering::SeqCst);
                return;
            }
            None => format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ),
        };
        peak.fetch_max(now, Ordering::SeqCst);
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
        open.fetch_sub(1, Ordering::SeqCst);
    }

    fn server(ranges: bool, size: usize) -> Server {
        limited(ranges, size, usize::MAX)
    }

    /// `limit`: richieste di parti servite insieme, le altre ricevono 503.
    fn limited(ranges: bool, size: usize, limit: usize) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
        let body: Arc<Vec<u8>> = Arc::new((0..size).map(|i| (i * 31 % 251) as u8).collect());
        let parts = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let open = Arc::new(AtomicUsize::new(0));
        let (b, p, k) = (body.clone(), parts.clone(), peak.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (b, p, o, k) = (b.clone(), p.clone(), open.clone(), k.clone());
                thread::spawn(move || serve(stream, &b, ranges, limit, &p, &o, &k));
            }
        });
        Server {
            url,
            body,
            parts,
            peak,
        }
    }

    fn request(url: &str) -> Request {
        Request {
            uri: url.to_owned(),
            cookie: "k=1".into(),
            referer: String::new(),
            agent: "Aegis".into(),
        }
    }

    #[test]
    fn many_connections_give_the_same_bytes() {
        let server = server(true, 9 * 1024 * 1024 + 123);
        let client = client().unwrap();
        let request = request(&server.url);
        let plan = probe(&client, &request, server.body.len() as i64, 8).unwrap();
        assert_eq!(plan.connections, 8);
        let dir = tempfile::tempdir().unwrap();
        let path = destination(&dir.path().join("file.bin")).unwrap();
        let last = Mutex::new(None);
        run(client, plan, request, path.clone(), Arc::default(), |p| {
            *last.lock().unwrap() = Some((p.state, p.received, p.connections));
        });
        assert_eq!(
            *last.lock().unwrap(),
            Some((State::Done, server.body.len() as u64, 8))
        );
        assert_eq!(fs::read(&path).unwrap(), *server.body);
        assert!(
            server.peak.load(Ordering::SeqCst) >= 4,
            "connessioni insieme"
        );
        assert!(server.parts.load(Ordering::SeqCst) >= 8);
        assert!(!dir.path().join("file.bin.aegis-part").exists());
    }

    /// Il server accetta solo 2 connessioni: il download finisce con quelle.
    #[test]
    fn refused_connections_leave_work_to_the_others() {
        let server = limited(true, 12 * 1024 * 1024 + 7, 2);
        let client = client().unwrap();
        let request = request(&server.url);
        let plan = probe(&client, &request, 0, 8).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = destination(&dir.path().join("file.bin")).unwrap();
        let seen = Mutex::new(Vec::new());
        run(client, plan, request, path.clone(), Arc::default(), |p| {
            seen.lock().unwrap().push((p.state, p.connections))
        });
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.last().unwrap().0, State::Done);
        assert_eq!(fs::read(&path).unwrap(), *server.body);
        assert!(server.peak.load(Ordering::SeqCst) <= 2);
        // La barra vede le connessioni che lavorano davvero, non le 8 chieste.
        assert!(
            seen.iter()
                .any(|(s, c)| *s == State::Running && (1..=2).contains(c))
        );
    }

    /// Nessuna parte accettata dopo la prova: fallisce, senza restare appeso.
    #[test]
    fn refusing_every_part_fails() {
        let server = limited(true, 4 * 1024 * 1024, 0);
        let client = client().unwrap();
        let request = request(&server.url);
        let plan = probe(&client, &request, 0, 4).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = destination(&dir.path().join("file.bin")).unwrap();
        let last = Mutex::new(None);
        let start = Instant::now();
        run(client, plan, request, path.clone(), Arc::default(), |p| {
            *last.lock().unwrap() = Some(p.state)
        });
        assert_eq!(*last.lock().unwrap(), Some(State::Failed));
        assert!(start.elapsed() < Duration::from_secs(20));
        assert!(!path.exists());
        assert!(!dir.path().join("file.bin.aegis-part").exists());
    }

    #[test]
    fn without_ranges_the_engine_downloads() {
        let server = server(false, 4 * 1024 * 1024);
        let client = client().unwrap();
        assert!(probe(&client, &request(&server.url), 0, 8).is_none());
    }

    #[test]
    fn small_files_or_one_connection_stay_single() {
        let server = server(true, 1024 * 1024 + 10);
        let client = client().unwrap();
        assert!(probe(&client, &request(&server.url), 0, 8).is_none());
        let big = self::server(true, 8 * 1024 * 1024);
        assert!(probe(&client, &request(&big.url), 0, 1).is_none());
        // Dimensione diversa da quella vista dal motore: è un'altra risposta.
        assert!(probe(&client, &request(&big.url), 5, 8).is_none());
        assert_eq!(
            probe(&client, &request(&big.url), 0, 32)
                .unwrap()
                .connections,
            8
        );
    }

    #[test]
    fn cancel_removes_the_partial_file() {
        let server = server(true, 16 * 1024 * 1024);
        let client = client().unwrap();
        let request = request(&server.url);
        let plan = probe(&client, &request, 0, 4).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = destination(&dir.path().join("file.bin")).unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        let last = Mutex::new(None);
        run(client, plan, request, path.clone(), cancel, |p| {
            *last.lock().unwrap() = Some(p.state)
        });
        assert_eq!(*last.lock().unwrap(), Some(State::Cancelled));
        assert!(!path.exists());
        assert!(!dir.path().join("file.bin.aegis-part").exists());
    }

    #[test]
    fn names_are_not_given_twice() {
        let dir = tempfile::tempdir().unwrap();
        let wanted = dir.path().join("a.zip");
        let first = destination(&wanted).unwrap();
        let second = destination(&wanted).unwrap();
        assert_ne!(first, second);
        assert!(second.ends_with("a (1).zip"));
        release(&first);
        release(&second);
    }

    #[test]
    fn stealing_halves_the_longest_part() {
        let part = |pos, end, busy| Part { pos, end, busy };
        let mut parts = vec![part(10, 10, false), part(0, 8 * MIN_PART, true)];
        let index = steal(&mut parts).unwrap();
        assert_eq!(parts[1].end, 4 * MIN_PART);
        assert_eq!(
            (parts[index].pos, parts[index].end),
            (4 * MIN_PART, 8 * MIN_PART)
        );
        // Una parte rimasta senza connessione passa prima di tutte.
        parts[0] = part(0, 5, false);
        assert_eq!(steal(&mut parts), Some(0));
        assert!(parts[0].busy);
        let mut tiny = vec![part(0, MIN_PART, true)];
        assert!(steal(&mut tiny).is_none());
    }

    /// Server vero con reindirizzamento al CDN: `cargo test -- --ignored public_server`.
    #[test]
    #[ignore = "usa la rete"]
    fn public_server() {
        let uri = "https://github.com/astroplanet04/AegisBrowser/releases/latest/download/AegisBrowser-linux-amd64.deb";
        let client = client().unwrap();
        let request = request(uri);
        let plan = probe(&client, &request, 0, 8).expect("il CDN accetta Range");
        assert!(plan.url.host_str() != Some("github.com"));
        // Il cookie non segue il reindirizzamento verso un altro sito.
        assert!(!plan.headers.contains_key(header::COOKIE));
        let dir = tempfile::tempdir().unwrap();
        let path = destination(&dir.path().join("a.deb")).unwrap();
        let state = Mutex::new(None);
        let single = client.get(uri).send().unwrap().bytes().unwrap();
        run(client, plan, request, path.clone(), Arc::default(), |p| {
            *state.lock().unwrap() = Some(p.state)
        });
        assert_eq!(*state.lock().unwrap(), Some(State::Done));
        assert_eq!(fs::read(&path).unwrap(), single.to_vec());
    }

    #[test]
    fn setting_defaults_to_eight() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), 8);
        save(dir.path(), 16).unwrap();
        assert_eq!(load(dir.path()), 16);
        assert!(save(dir.path(), 7).is_err());
        fs::write(dir.path().join(FILE_NAME), "999").unwrap();
        assert_eq!(load(dir.path()), 8);
    }
}
