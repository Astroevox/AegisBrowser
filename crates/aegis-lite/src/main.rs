//! AegisBrowser per Linux e macOS: la stessa barra (HTML e JS) e la stessa logica
//! Rust della versione Windows, sopra il motore WebKit del sistema.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[path = "../../aegis-desktop/src/address.rs"]
mod address;
mod blocker;
#[path = "../../aegis-desktop/src/bookmarks.rs"]
mod bookmarks;
#[path = "../../aegis-desktop/src/drm.rs"]
mod drm;
// Fogli di stile degli strumenti: qui si iniettano, senza estensioni.
#[allow(dead_code)]
#[path = "../../aegis-desktop/src/extensions.rs"]
mod extensions;
#[path = "../../aegis-desktop/src/layout.rs"]
mod layout;
#[path = "../../aegis-desktop/src/lists.rs"]
mod lists;
#[allow(dead_code)]
#[path = "../../aegis-desktop/src/native_panel.rs"]
mod native_panel;
#[path = "../../aegis-desktop/src/passwords.rs"]
mod passwords;
mod platform;
mod qa;
#[path = "../../aegis-desktop/src/reader.rs"]
mod reader;
mod rules;
mod runtime;
#[path = "../../aegis-desktop/src/shell_page.rs"]
mod shell_page;
mod shell_profile;
#[path = "../../aegis-desktop/src/shot.rs"]
mod shot;
#[path = "../../aegis-desktop/src/sync.rs"]
mod sync;
#[path = "../../aegis-desktop/src/translation.rs"]
mod translation;
#[path = "../../aegis-desktop/src/update.rs"]
mod update;
#[path = "../../aegis-desktop/src/utilities.rs"]
mod utilities;

pub(crate) use address::{allowed, external, shell_origin};
use blocker::Blocker;
use layout::{Layout, Slot, full, page_rect, side_rect};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy},
    window::{ResizeDirection, Window, WindowBuilder},
};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder};

/// Numero riservato alla vista del pannello laterale: non è mai una scheda.
const SIDE: u64 = 900_000_000;
const IDLE: &str = include_str!("../../aegis-desktop/src/idle.js");
const SPEAK: &str = include_str!("../../aegis-desktop/src/speak.js");
const SITE_MUTE: &str = include_str!("../../aegis-desktop/src/site_mute.js");

pub(crate) enum Msg {
    Command(String),
    PageUpdate(u64, String),
    OpenTab(u64, String),
    Shortcut(u64, String, bool),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    External(String),
    Panel(u64, i32),
    PanelReady(u64),
    Memo(u64, String),
    SuspendReady(u64, u8),
    Download(u64, PathBuf, DownloadState),
    /// Byte ricevuti e totale previsto (0 se il server non lo dice).
    Progress(PathBuf, u64, u64),
    /// Link lasciato sul bordo della finestra: va aperto in una finestra nuova.
    DragOut(u64, String),
    /// Larghezza in px CSS che chiede la pagina del pannello laterale.
    SideFit(f64),
    /// La pagina chiede i filtri estetici, con le sue classi e i suoi id.
    Cosmetic(u64, Option<String>),
    /// La pagina chiede contenuti protetti che il motore non riproduce.
    Drm(u64, String),
    SideLoaded,
    /// Pagina caricata: si applicano stili degli strumenti e lingua.
    Loaded(u64),
    /// Testo estratto da tradurre.
    Segments(u64, u64, Vec<String>),
    Update(update::Event),
    /// Risposta pronta per la barra, composta solo da codice e JSON.
    Script(String),
    Rules(Option<String>),
    Passwords(passwords::Event),
    /// È il momento di preparare la vista di riserva per la prossima scheda.
    Prewarm,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Primary,
    Window,
    Private,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            // Vuoto come su Windows: il JavaScript riconosce così la finestra principale.
            Self::Primary => "",
            Self::Window => "window",
            Self::Private => "private",
        }
    }
}

pub(crate) fn data_dir() -> PathBuf {
    std::env::var_os("AEGIS_DATA")
        .map(PathBuf::from)
        .or_else(|| dirs::data_dir().map(|d| d.join("AegisBrowser")))
        .unwrap_or_else(|| PathBuf::from(".aegis"))
}

const OS: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "linux") {
    "linux"
} else {
    "windows"
};

fn toolbar_html(mode: Mode) -> String {
    let mut html = shell_page::shell(mode.name()).replacen(
        "</style>",
        concat!(include_str!("lite.css"), "</style>"),
        1,
    );
    if let Some(end) = html.rfind("</script>") {
        html.insert_str(end, &include_str!("lite.js").replace("__OS__", OS));
    }
    html
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DownloadState {
    Running,
    Done,
    Failed,
    Cancelled,
}

fn download_folder() -> PathBuf {
    dirs::download_dir().unwrap_or_else(data_dir)
}

fn can_reveal(folder: &Path, path: &Path) -> bool {
    path.is_absolute() && path.parent() == Some(folder) && path.is_file()
}

/// Nome ed estensione per numerare i doppioni: "x.tar.gz" diventa "x (1).tar.gz".
fn split_extension(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.').filter(|&i| i > 0) else {
        return (name, "");
    };
    let dot = name[..dot]
        .strip_suffix(".tar")
        .filter(|stem| !stem.is_empty())
        .map_or(dot, str::len);
    name.split_at(dot)
}

#[derive(Default)]
struct DownloadQueue {
    next: u64,
    active: HashMap<PathBuf, u64>,
    /// Annullati dalla persona: il loro errore non è un errore.
    cancelled: HashSet<u64>,
}

impl DownloadQueue {
    fn start(&mut self, folder: &Path, name: &str) -> Option<(u64, PathBuf)> {
        let (stem, extension) = split_extension(name);
        // Il primo trasferimento può non aver creato ancora il file.
        let path = std::iter::once(folder.join(name))
            .chain((1..1000).map(|n| folder.join(format!("{stem} ({n}){extension}"))))
            .find(|p| !p.exists() && !self.active.contains_key(p))?;
        self.next += 1;
        self.active.insert(path.clone(), self.next);
        Some((self.next, path))
    }

    fn finish(&mut self, path: Option<&Path>) -> Option<(u64, PathBuf)> {
        // Due richieste allo stesso URL possono terminare in ordine inverso.
        let (path, key) = self.active.remove_entry(path?)?;
        Some((key, path))
    }

    fn path_of(&self, key: u64) -> Option<PathBuf> {
        self.active
            .iter()
            .find_map(|(path, &k)| (k == key).then(|| path.clone()))
    }
}

struct App {
    win: Window,
    proxy: EventLoopProxy<Msg>,
    ui: WebView,
    ui_ctx: WebContext,
    ctx: WebContext,
    views: HashMap<u64, WebView>,
    side: Option<(String, WebView)>,
    /// Zoom del pannello scelto dalla persona; `None` lo adatta alla pagina.
    side_zoom: Option<f64>,
    side_scale: f64,
    /// Strumenti di stile attivi, uno per bit come su Windows.
    style_mask: u16,
    /// Siti chiusi da cancellare appena c'è una vista delle pagine.
    pending_clear: Vec<lists::Clearing>,
    panel: Option<native_panel::Panel>,
    /// Vista già avviata, senza scheda: la prossima pagina non aspetta che
    /// WebKit crei un processo. L'id della scheda si scrive quando la si usa.
    spare: Option<(Arc<AtomicU64>, WebView)>,
    spare_pending: bool,
    current: u64,
    insets: Layout,
    saver: bool,
    unsaved: HashSet<u64>,
    waiting: Vec<String>,
    blocker: Blocker,
    shield: String,
    /// Ultime regole compilate: le stesse non si ricompilano.
    rules: Option<Option<String>>,
    dir: PathBuf,
    mode: Mode,
    sources: Vec<bookmarks::Source>,
    downloads: Rc<RefCell<DownloadQueue>>,
    downloads_hooked: bool,
    /// Download in corso osservati leggendo la dimensione del file.
    #[cfg(not(target_os = "linux"))]
    polls: HashMap<u64, std::sync::Arc<std::sync::atomic::AtomicBool>>,
    updater: update::Updater,
    passwords: passwords::Passwords,
    run: u64,
}

impl App {
    fn script(&self, code: &str) {
        let _ = self.ui.evaluate_script(code);
    }

    fn page(&mut self, id: u64, url: &str) -> wry::Result<WebView> {
        if id == SIDE {
            let view = self.build_page(Arc::new(AtomicU64::new(id)))?;
            view.load_url(url)?;
            return Ok(view);
        }
        let view = match self.spare.take() {
            Some((slot, view)) => {
                slot.store(id, Ordering::Relaxed);
                let _ = view.set_bounds(page_rect(&self.win, &self.insets, Slot::Whole));
                // replace: la pagina vuota della riserva non resta nella cronologia.
                view.evaluate_script(&format!("location.replace({})", json!(url)))?;
                view
            }
            None => {
                let view = self.build_page(Arc::new(AtomicU64::new(id)))?;
                view.load_url(url)?;
                view
            }
        };
        self.schedule_spare();
        Ok(view)
    }

    /// Prepara la riserva poco dopo, quando la pagina appena aperta ha già iniziato.
    fn schedule_spare(&mut self) {
        if self.spare.is_some() || self.spare_pending || !spare_allowed() {
            return;
        }
        self.spare_pending = true;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let _ = proxy.send_event(Msg::Prewarm);
        });
    }

    fn prewarm(&mut self) {
        self.spare_pending = false;
        if self.spare.is_some() || !spare_allowed() {
            return;
        }
        let slot = Arc::new(AtomicU64::new(0));
        if let Ok(view) = self.build_page(slot.clone()) {
            let _ = view.set_visible(false);
            // Una pagina vuota basta ad avviare il processo di WebKit.
            if view.load_url("about:blank").is_ok() {
                self.spare = Some((slot, view));
            }
        }
    }

    /// Una vista delle pagine. `slot` contiene l'id della scheda: 0 finché la
    /// vista è di riserva, e in quel caso i suoi messaggi si ignorano.
    fn build_page(&mut self, slot: Arc<AtomicU64>) -> wry::Result<WebView> {
        let title = self.proxy.clone();
        let load = self.proxy.clone();
        let popup = self.proxy.clone();
        let keys = self.proxy.clone();
        let gate = passwords::Gate::default();
        let quota = std::cell::Cell::new((std::time::Instant::now(), 0u32));
        let (ipc_slot, title_slot, load_slot, popup_slot) =
            (slot.clone(), slot.clone(), slot.clone(), slot);
        let mut builder = WebViewBuilder::new_with_web_context(&mut self.ctx)
            .with_bounds(page_rect(&self.win, &self.insets, Slot::Whole))
            .with_incognito(self.mode == Mode::Private)
            // Anche le cornici interne passano di qui: oltre a HTTPS servono
            // gli indirizzi generati dalla pagina stessa.
            .with_navigation_handler(|s| {
                allowed(&s)
                    || ["about:", "data:", "blob:"]
                        .iter()
                        .any(|p| s.starts_with(p))
            })
            .with_initialization_script(include_str!("keys.js"))
            .with_initialization_script(include_str!("../../aegis-desktop/src/cosmetic.js"))
            .with_initialization_script(include_str!("../../aegis-desktop/src/drm.js"))
            .with_initialization_script(include_str!("../../aegis-desktop/src/drag_out.js"))
            .with_initialization_script(include_str!("../../aegis-desktop/src/side_fit.js"))
            .with_initialization_script(passwords::page_script())
            .with_ipc_handler(move |request| {
                let id = ipc_slot.load(Ordering::Relaxed);
                if id == 0 {
                    return;
                }
                if let Some(event) =
                    passwords::message(id, &gate, request.body(), &request.uri().to_string())
                {
                    let _ = keys.send_event(Msg::Passwords(event));
                    return;
                }
                if let Some(need) = request.body().strip_prefix("sideFit:") {
                    if id == SIDE
                        && let Ok(need) = need.parse::<f64>()
                    {
                        let _ = keys.send_event(Msg::SideFit(need));
                    }
                    return;
                }
                if let Some(url) = request.body().strip_prefix("dragOut:") {
                    if allowed(url) {
                        let _ = keys.send_event(Msg::DragOut(id, url.to_owned()));
                    }
                    return;
                }
                if let Some(system) = request.body().strip_prefix("drm:") {
                    let _ = keys.send_event(Msg::Drm(id, system.chars().take(60).collect()));
                    return;
                }
                if let Some(names) = request.body().strip_prefix("cosmetic") {
                    // Al massimo 40 richieste al secondo, come su Windows: il resto si ignora.
                    let (start, count) = quota.get();
                    let (start, count) = if start.elapsed() > std::time::Duration::from_secs(1) {
                        (std::time::Instant::now(), 0)
                    } else {
                        (start, count)
                    };
                    quota.set((start, count + 1));
                    if count < 40 {
                        let names = names.strip_prefix(':').map(str::to_owned);
                        let _ = keys.send_event(Msg::Cosmetic(id, names));
                    }
                    return;
                }
                // I siti possono scrivere qui: si accettano solo scorciatoie innocue.
                let mut parts = request.body().split(':');
                if let (Some("key"), Some(key), Some(shift)) =
                    (parts.next(), parts.next(), parts.next())
                    && matches!(
                        key,
                        "l" | "t"
                            | "w"
                            | "d"
                            | "h"
                            | "b"
                            | "j"
                            | "k"
                            | "r"
                            | "a"
                            | "s"
                            | "tab"
                            | "1"
                            | "2"
                            | "3"
                            | "4"
                            | "5"
                            | "6"
                            | "7"
                            | "8"
                            | "9"
                    )
                {
                    let _ = keys.send_event(Msg::Shortcut(id, key.to_owned(), shift == "1"));
                }
            })
            .with_document_title_changed_handler(move |text| {
                let id = title_slot.load(Ordering::Relaxed);
                if id == 0 {
                    return;
                }
                let text: String = text.chars().take(512).collect();
                let _ = title.send_event(Msg::PageUpdate(
                    id,
                    format!("update({id},'title',{})", json!(text)),
                ));
            })
            .with_on_page_load_handler(move |event, url| {
                let id = load_slot.load(Ordering::Relaxed);
                if id == 0 || !allowed(&url) {
                    return;
                }
                let mut code = format!("update({id},'url',{});", json!(url));
                if matches!(event, PageLoadEvent::Finished) {
                    code.push_str(&format!("update({id},'visited',true);"));
                    let _ = load.send_event(if id == SIDE {
                        Msg::SideLoaded
                    } else {
                        Msg::Loaded(id)
                    });
                }
                let _ = load.send_event(Msg::PageUpdate(id, code));
            })
            .with_new_window_req_handler(move |url, _| {
                let id = popup_slot.load(Ordering::Relaxed);
                if id != 0 && allowed(&url) {
                    let _ = popup.send_event(Msg::OpenTab(id, url));
                }
                NewWindowResponse::Deny
            });
        // Su Linux i gestori valgono per tutto il contesto: si registrano una volta.
        let hook = !cfg!(target_os = "linux") || !self.downloads_hooked;
        if hook {
            self.downloads_hooked = true;
            let started = self.downloads.clone();
            let finished = self.downloads.clone();
            let report = self.proxy.clone();
            let done = self.proxy.clone();
            builder = builder
                .with_download_started_handler(move |_, path| {
                    #[cfg(feature = "qa")]
                    eprintln!("Aegis qa: destinazione {}", path.display());
                    let Some((key, target)) = started
                        .borrow_mut()
                        .start(&download_folder(), &file_name(path))
                    else {
                        return false;
                    };
                    *path = target;
                    let _ =
                        report.send_event(Msg::Download(key, path.clone(), DownloadState::Running));
                    true
                })
                .with_download_completed_handler(move |_, target, ok| {
                    // Il prestito della coda finisce qui: sotto la si riprende.
                    let ended = finished.borrow_mut().finish(target.as_deref());
                    if let Some((key, path)) = ended {
                        let state = if ok {
                            DownloadState::Done
                        } else if finished.borrow_mut().cancelled.remove(&key) {
                            DownloadState::Cancelled
                        } else {
                            DownloadState::Failed
                        };
                        let _ = done.send_event(Msg::Download(key, path, state));
                    }
                });
        }
        let view = platform::attach(builder, &self.win)?;
        platform::filter_view(&view);
        // Prima del primo caricamento: anche la prima pagina è protetta.
        let _ = view.set_document_script(&self.blocker.document_script());
        #[cfg(target_os = "linux")]
        if hook {
            let proxy = self.proxy.clone();
            platform::watch_downloads(&view, move |path, received, total| {
                let _ = proxy.send_event(Msg::Progress(path, received, total));
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = hook;
        Ok(view)
    }

    /// Dove il motore non dà l'avanzamento, lo si legge dalla dimensione del
    /// file mentre cresce. Il totale resta sconosciuto.
    #[cfg(not(target_os = "linux"))]
    fn poll_download(&mut self, key: u64, path: &Path, state: DownloadState) {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        if state != DownloadState::Running {
            if let Some(stop) = self.polls.remove(&key) {
                stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.polls.insert(key, stop.clone());
        let proxy = self.proxy.clone();
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            let mut last = u64::MAX;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                if size != last && !stop.load(Ordering::Relaxed) {
                    last = size;
                    if proxy
                        .send_event(Msg::Progress(path.clone(), size, 0))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        });
    }

    fn layout(&mut self) {
        let _ = self.ui.set_bounds(full(&self.win));
        let pair = self.insets.split.filter(|[a, b]| {
            a != b
                && [a, b].contains(&&self.current)
                && self.views.contains_key(a)
                && self.views.contains_key(b)
        });
        for (id, view) in &self.views {
            let slot = match pair {
                Some([a, _]) if *id == a => Some(Slot::Left),
                Some([_, b]) if *id == b => Some(Slot::Right),
                Some(_) => None,
                None => (*id == self.current).then_some(Slot::Whole),
            }
            .filter(|_| !self.insets.cover);
            let _ = view.set_visible(slot.is_some());
            if let Some(slot) = slot {
                let _ = view.set_bounds(page_rect(&self.win, &self.insets, slot));
            }
        }
        if let Some((_, side)) = &self.side {
            let _ = side.set_visible(!self.insets.cover && self.insets.right > 0.);
            let _ = side.set_bounds(side_rect(&self.win, &self.insets));
        }
    }

    fn go(&mut self, id: u64, url: &str) {
        let loaded = allowed(url)
            && match self.views.get(&id) {
                Some(view) => view.load_url(url).is_ok(),
                None => match self.page(id, url) {
                    Ok(view) => {
                        self.views.insert(id, view);
                        if !self.pending_clear.is_empty() {
                            self.clear_pending();
                        }
                        true
                    }
                    Err(_) => false,
                },
            };
        if !loaded {
            self.script(&format!("update({id},'error',true)"));
        }
        self.panel = None;
        self.layout();
    }

    /// Apre un sito nel pannello; con testo vuoto chiude la vista.
    fn open_side(&mut self, value: &str) {
        let Some(url) = external(value) else {
            self.side = None;
            return;
        };
        if self.side.as_ref().is_none_or(|(open, _)| *open != url) {
            self.side = None;
            match self.page(SIDE, &url) {
                Ok(view) => {
                    self.side = Some((url, view));
                    self.side_refit();
                }
                Err(_) => self.script("studio.sideFailed()"),
            }
        }
        self.layout();
    }

    /// Riparte dallo zoom scelto (o dal 100%) e, in automatico, rimisura la pagina.
    fn side_refit(&mut self) {
        let Some((_, view)) = &self.side else {
            return;
        };
        self.side_scale = self.side_zoom.unwrap_or(1.);
        let _ = view.zoom(self.side_scale);
        if self.side_zoom.is_none() {
            let _ = view.evaluate_script("window.__aegisFit?.()");
        }
    }

    /// Cancella i dati dei siti chiusi: i dati sono del contesto, basta una vista qualsiasi.
    fn clear_pending(&mut self) {
        if self.mode == Mode::Private {
            self.pending_clear.clear();
            return;
        }
        let side = self.side.as_ref().map(|(_, view)| view);
        let Some(view) = self.views.values().chain(side).next() else {
            return;
        };
        for clearing in std::mem::take(&mut self.pending_clear) {
            platform::clear_sites(view, move |domain| clearing.covers(domain));
        }
    }

    fn idle(&mut self, id: u64) {
        if self.saver
            && id != self.current
            && let Some(view) = self.views.get(&id)
        {
            let reply = self.proxy.clone();
            let _ = view.evaluate_script_with_callback(IDLE, move |state| {
                let _ = reply.send_event(Msg::SuspendReady(id, state.parse().unwrap_or(0)));
            });
        }
    }

    /// Ricompila il blocco fuori dal thread dell'interfaccia.
    fn rebuild_rules(&self) {
        let (blocker, dir, reply) = (self.blocker.clone(), self.dir.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let rules = blocker.plain(&dir).map(|plain| rules::encode(&plain));
            let _ = reply.send_event(Msg::Rules(rules));
        });
    }

    fn spawn(&self, private: bool, url: &str) {
        let started = std::env::current_exe().and_then(|exe| {
            let mut command = std::process::Command::new(exe);
            command.arg(if private { "--private" } else { "--window" });
            if let Some(url) = external(url) {
                command.arg(url);
            }
            command.spawn()
        });
        if started.is_err() {
            self.script("inform('Nuova finestra','Impossibile aprire un’altra finestra.')");
        }
    }

    /// La cronologia sopravvive al riavvio. Limita la selezione alla cartella di download.
    fn reveal(&self, value: &str) {
        let path = Path::new(value);
        if !can_reveal(&download_folder(), path) {
            return;
        }
        let _ = if cfg!(target_os = "macos") {
            std::process::Command::new("open")
                .arg("-R")
                .arg(path)
                .spawn()
        } else {
            std::process::Command::new(if cfg!(windows) {
                "explorer"
            } else {
                "xdg-open"
            })
            .arg(path.parent().unwrap_or(path))
            .spawn()
        };
    }

    fn import_bookmarks(&self, value: &str) {
        let source = value
            .parse::<usize>()
            .ok()
            .and_then(|i| self.sources.get(i).cloned());
        if source.is_none() && value != "file" {
            return;
        }
        let reply = self.proxy.clone();
        let send = move |found: Vec<bookmarks::Bookmark>| {
            let _ = reply.send_event(Msg::Script(format!("studio.imported({})", json!(found))));
        };
        match source {
            Some(source) => drop(std::thread::spawn(move || send(source.read()))),
            // La finestra di scelta del file vive sul thread principale.
            None => {
                if let Some(found) = bookmarks::pick() {
                    send(found);
                }
            }
        }
    }

    fn sync_status(&self, failed: Option<String>) {
        self.script(&format!(
            "studio.syncStatus({})",
            json!({"url": sync::address(&self.dir), "error": failed})
        ));
    }

    fn sync_setup(&self, value: &str) {
        if value.is_empty() {
            sync::disable(&self.dir);
        }
        if value.is_empty() || value == "status" {
            self.sync_status(None);
            return;
        }
        let Ok((url, phrase)) = serde_json::from_str::<(String, String)>(value) else {
            return;
        };
        if !allowed(&url) {
            self.sync_status(Some("Serve un indirizzo HTTPS.".into()));
            return;
        }
        let (dir, reply) = (self.dir.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let outcome = sync::configure(&dir, &url, &phrase);
            let status = json!({"url": sync::address(&dir), "error": outcome.err(), "ready": true});
            let _ = reply.send_event(Msg::Script(format!("studio.syncStatus({status})")));
        });
    }

    fn sync_now(&self, value: &str) {
        let Ok(local) = serde_json::from_str::<Value>(value) else {
            return;
        };
        let (dir, reply) = (self.dir.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let result = match sync::sync(&dir, local) {
                Ok(data) => json!({"data": data}),
                Err(error) => json!({"error": error}),
            };
            let _ = reply.send_event(Msg::Script(format!("studio.synced({result})")));
        });
    }

    fn command(&mut self, raw: &str, flow: &mut ControlFlow) {
        let Ok((name, id, value)) = serde_json::from_str::<(String, u64, String)>(raw) else {
            return;
        };
        if qa::command(self, &name, id, &value, flow) {
            return;
        }
        let view = self.views.get(&id);
        match name.as_str() {
            "ready" => {
                self.schedule_spare();
                self.script(&compact_status(&self.dir, false));
                self.updater.check(&self.proxy, false);
                for url in std::mem::take(&mut self.waiting) {
                    self.script(&format!("add({})", json!(url)));
                }
            }
            "go" => self.go(id, &value),
            "select" => {
                self.current = id;
                self.panel = None;
                if !self.views.contains_key(&id) {
                    let _ = self.ui.focus();
                }
                self.layout();
            }
            "drop" => {
                if let Ok(key) = value.parse() {
                    self.views.remove(&key);
                }
            }
            "back" => drop(view.map(|v| v.evaluate_script("history.back()"))),
            "forward" => drop(view.map(|v| v.evaluate_script("history.forward()"))),
            "stop" => drop(view.map(|v| v.evaluate_script("window.stop()"))),
            "reload" | "refresh" => drop(view.map(|v| v.evaluate_script("location.reload()"))),
            "print" => drop(view.map(|v| v.print())),
            "zoom" => {
                if let (Some(view), Ok(zoom)) = (view, value.parse::<f64>()) {
                    let _ = view.zoom(zoom.clamp(0.5, 3.));
                }
            }
            "layoutChange" => {
                if let Ok(layout) = serde_json::from_str::<Layout>(&value) {
                    let resized = layout.checked().right != self.insets.right;
                    self.insets = layout.checked();
                    self.layout();
                    if resized && self.insets.right > 0. {
                        self.side_refit();
                    }
                }
            }
            "side" => self.open_side(&value),
            "sideZoom" => {
                self.side_zoom = value
                    .parse::<f64>()
                    .ok()
                    .filter(|z| z.is_finite())
                    .map(|z| z.clamp(0.3, 2.));
                self.side_refit();
            }
            "speak" => {
                if let Some(view) = view {
                    let reply = self.proxy.clone();
                    let script = SPEAK.replace("__STOP__", &(value == "stop").to_string());
                    let _ = view.evaluate_script_with_callback(&script, move |result| {
                        let _ = reply.send_event(Msg::Script(format!(
                            "studio.speaking({id},{})",
                            result == "true"
                        )));
                    });
                }
            }
            "reading" => {
                if let Some(view) = view {
                    reader::apply(view, self.proxy.clone(), id, &value);
                }
            }
            "pageColor" => {
                if let Some(view) = view {
                    let reply = self.proxy.clone();
                    let _ = view.evaluate_script_with_callback(
                        "document.querySelector('meta[name=\"theme-color\"]')?.content||''",
                        move |result| {
                            let color: String = serde_json::from_str(&result).unwrap_or_default();
                            let color: String = color.chars().take(32).collect();
                            let _ = reply.send_event(Msg::Script(format!(
                                "studio.pageColor({id},{})",
                                json!(color)
                            )));
                        },
                    );
                }
            }
            "shield" => {
                if value != self.shield {
                    let cookies = self.blocker.configure(&value);
                    self.shield = value;
                    if cookies {
                        // La lista dei cookie può mancare: prima si scarica.
                        let (blocker, dir, reply) =
                            (self.blocker.clone(), self.dir.clone(), self.proxy.clone());
                        std::thread::spawn(move || {
                            blocker.update_lists(&dir);
                            let rules = blocker.plain(&dir).map(|plain| rules::encode(&plain));
                            let _ = reply.send_event(Msg::Rules(rules));
                        });
                    } else {
                        self.rebuild_rules();
                    }
                }
            }
            "sitePrefs" => {
                let (images, script) = self.blocker.configure_sites(&value);
                if images {
                    self.rebuild_rules();
                }
                if script {
                    let script = self.blocker.document_script();
                    let side = self.side.as_ref().map(|(_, view)| view);
                    let spare = self.spare.as_ref().map(|(_, view)| view);
                    for view in self.views.values().chain(side).chain(spare) {
                        let _ = view.set_document_script(&script);
                    }
                }
            }
            "siteClosed" => {
                if let Some(clearing) = lists::Clearing::parse(&value)
                    && !clearing.sites.is_empty()
                {
                    self.pending_clear.push(clearing);
                    self.clear_pending();
                }
            }
            "siteMute" => {
                if let Some(view) = view {
                    let _ = view.evaluate_script(&format!("{}({})", SITE_MUTE, value == "on"));
                }
            }
            "panel" => {
                let side = self.side.is_some() && self.insets.right > 0. && !self.insets.cover;
                if self.current == id && (self.views.contains_key(&id) || side) {
                    self.panel = native_panel::open(
                        &self.win,
                        &mut self.ui_ctx,
                        false,
                        self.proxy.clone(),
                        &value,
                        false,
                    );
                }
                if self.panel.is_none() {
                    self.script("dismiss()");
                }
            }
            "panelSync" if self.current == id => {
                if let Some(panel) = &self.panel {
                    panel.sync(&value);
                }
            }
            "hidePanel" => {
                if self.panel.as_ref().map(|p| p.token) == value.parse().ok() {
                    self.panel = None;
                }
            }
            "prefetch" => {
                if let Some(host) = address::prefetch_host(&value) {
                    let spare = self.spare.as_ref().map(|(_, view)| view);
                    platform::prefetch_dns(self.views.values().chain(spare).next(), host);
                }
            }
            "memory" => self.saver = value == "on",
            // Strumenti della pagina: fogli di stile e comandi su richiesta.
            "styles" => {
                if let Ok(mask) = value.parse::<u16>() {
                    self.style_mask = mask;
                    let change = extensions::apply(mask);
                    let sheet = extensions::page_styles();
                    for view in self.views.values() {
                        if mask != 0 {
                            let _ = view.evaluate_script(&sheet);
                        }
                        let _ = view.evaluate_script(&change);
                    }
                }
            }
            "utility" if self.current == id => {
                if let Some(view) = view {
                    utilities::run(view, id, self.proxy.clone(), &value);
                }
            }
            // Traduzione locale, con lo stesso motore della versione Windows.
            "extract" => {
                if let (Some(view), Ok(job)) = (view, value.parse::<u64>()) {
                    translation::extract(view, self.proxy.clone(), id, job);
                }
            }
            "translated" => {
                if let Some(view) = view {
                    translation::write(view, &value);
                }
            }
            "original" => {
                if let (Some(view), Ok(job)) = (view, value.parse::<u64>()) {
                    let _ = view.evaluate_script(&format!("window.__aegisPage?.({job},-1,[])"));
                }
            }
            "idle" => self.idle(id),
            "updateCheck" => self.updater.check(&self.proxy, true),
            "updateInstall" => self.updater.install(&self.proxy, &value),
            "newWindow" => self.spawn(false, &value),
            "privateWindow" => self.spawn(true, &value),
            "downloadReveal" => self.reveal(&value),
            "downloadCancel" => {
                let path = value
                    .parse()
                    .ok()
                    .and_then(|key| self.downloads.borrow().path_of(key).map(|p| (key, p)));
                if let Some((key, path)) = path {
                    self.downloads.borrow_mut().cancelled.insert(key);
                    if !platform::cancel_download(&path) {
                        self.downloads.borrow_mut().cancelled.remove(&key);
                    }
                }
            }
            "thumb" if id == self.current => {
                if let Some(view) = view {
                    let reply = self.proxy.clone();
                    platform::snapshot(view, move |png| {
                        if let Some(png) = png.filter(|p| p.len() < 4 * 1024 * 1024) {
                            use base64::Engine as _;
                            let data = format!(
                                "data:image/png;base64,{}",
                                base64::engine::general_purpose::STANDARD.encode(png)
                            );
                            let _ = reply.send_event(Msg::Script(format!(
                                "studio.thumbnail({id},{})",
                                json!(data)
                            )));
                        }
                    });
                }
            }
            "openElsewhere" => {
                let opened = allowed(&value) && drm::find().is_some_and(|b| b.open(&value).is_ok());
                if !opened {
                    self.script(
                        "inform('Altro browser','Nessun browser compatibile trovato su questo computer.')",
                    );
                }
            }
            "screenshot" => {
                if let Some(view) = view {
                    let name = shot::name(&view.url().unwrap_or_default(), &value);
                    let reply = self.proxy.clone();
                    platform::capture_page(view, shot::MAX_HEIGHT, move |png| {
                        // Scrittura fuori dal thread dell'interfaccia.
                        std::thread::spawn(move || {
                            let saved = png.and_then(|png| {
                                Some((shot::save(&download_folder(), &name, &png).ok()?, png))
                            });
                            let script = saved.map_or_else(
                                || "screenshotFailed()".to_owned(),
                                |(path, png)| shot::event(&path, &png),
                            );
                            let _ = reply.send_event(Msg::Script(script));
                        });
                    });
                }
            }
            "compact" => {
                let failed = !matches!(value.as_str(), "on" | "off")
                    || compact_save(&self.dir, value == "on").is_err();
                self.script(&compact_status(&self.dir, failed));
            }
            "bookmarkSources" => {
                self.sources = bookmarks::discover();
                self.script(&format!("studio.sources({})", json!(&self.sources)));
            }
            "bookmarkImport" => self.import_bookmarks(&value),
            "syncSetup" => self.sync_setup(&value),
            "syncNow" => self.sync_now(&value),
            "autofill" => self.passwords.on = value == "on",
            "passwords" => {
                let host = passwords::Host {
                    views: &self.views,
                    side: self.side.as_ref().map(|(_, view)| view),
                    current: self.current,
                    scale: self.win.scale_factor(),
                    proxy: &self.proxy,
                };
                if let Some(code) = self.passwords.command(id, &value, &host) {
                    self.script(&code);
                }
            }
            "min" => self.win.set_minimized(true),
            "max" => self.win.set_maximized(!self.win.is_maximized()),
            "quit" => *flow = ControlFlow::Exit,
            "drag" => drop(self.win.drag_window()),
            "resize" if !self.win.is_maximized() => {
                use ResizeDirection::*;
                let direction = match value.as_str() {
                    "n" => North,
                    "s" => South,
                    "w" => West,
                    "e" => East,
                    "nw" => NorthWest,
                    "ne" => NorthEast,
                    "sw" => SouthWest,
                    "se" => SouthEast,
                    _ => return,
                };
                let _ = self.win.drag_resize_window(direction);
            }
            _ => {}
        }
    }

    fn message(&mut self, message: Msg, flow: &mut ControlFlow) {
        match message {
            Msg::Command(raw) => self.command(&raw, flow),
            Msg::PageUpdate(source, code) => {
                if self.views.contains_key(&source) {
                    self.script(&code);
                }
            }
            Msg::OpenTab(source, url) => {
                if source == SIDE || self.current == source {
                    self.script(&format!("add({})", json!(url)));
                }
            }
            Msg::Shortcut(source, key, shift) => {
                if self.current == source {
                    let _ = self.ui.focus();
                    self.script(&format!("shortcut('{key}',{shift})"));
                }
            }
            Msg::External(url) => {
                if let Some(url) = external(&url) {
                    self.script(&format!("add({})", json!(url)));
                    self.win.set_focus();
                }
            }
            Msg::PanelReady(token) => self.script(&format!("panelReady({token})")),
            Msg::Panel(token, index) => {
                // La X di un suggerimento lascia aperto l'elenco.
                if self
                    .panel
                    .as_ref()
                    .is_some_and(|p| p.token == token && p.omnibox && p.keep.contains(&index))
                {
                    let _ = self.ui.focus();
                    self.script(&format!(
                        "omnibox.keepTyping();panelResult({token},{index})"
                    ));
                } else if self.panel.as_ref().is_some_and(|p| p.token == token) {
                    self.panel = None;
                    self.script(&format!("panelResult({token},{index})"));
                }
            }
            Msg::Memo(token, text) => {
                if self.panel.as_ref().is_some_and(|p| p.token == token) {
                    self.panel = None;
                    self.script(&format!("panelResult({token},0,{})", json!(text)));
                }
            }
            Msg::SuspendReady(source, state) => {
                // WebKit sospende da solo le viste nascoste: qui si segna soltanto
                // che la scheda si può chiudere dopo cinque minuti.
                if state == 2 {
                    self.unsaved.insert(source);
                } else {
                    self.unsaved.remove(&source);
                }
                if self.saver && source != self.current {
                    let keep = self.unsaved.contains(&source);
                    self.script(&format!("idleResult({source},{},{keep})", state != 0));
                }
            }
            Msg::Download(key, path, state) => {
                if state == DownloadState::Cancelled {
                    // Il file a metà non serve a nessuno.
                    let _ = std::fs::remove_file(&path);
                }
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                #[cfg(not(target_os = "linux"))]
                self.poll_download(key, &path, state);
                self.script(&format!(
                    "downloadEvent({})",
                    json!({
                        "run": self.run, "key": key, "name": file_name(&path),
                        "path": path.to_string_lossy(), "state": state,
                        // WebKit comunica il percorso finale, non la dimensione prevista.
                        "received": size, "total": if state == DownloadState::Done { size } else { 0 },
                    })
                ));
            }
            Msg::SideLoaded => self.side_refit(),
            Msg::Loaded(source) => {
                if let Some(view) = self.views.get(&source) {
                    // Con gli stili spenti il foglio non serve: aggiungerlo a ogni
                    // pagina costerebbe un ricalcolo completo dello stile.
                    if self.style_mask != 0 {
                        let _ = view.evaluate_script(&extensions::page_styles());
                        let _ = view.evaluate_script(&extensions::apply(self.style_mask));
                    }
                    translation::detect(view, self.proxy.clone(), source);
                }
            }
            Msg::Segments(source, job, text) => {
                if self.views.contains_key(&source) {
                    self.script(&format!(
                        "translateSegments({source},{job},{})",
                        json!(text)
                    ));
                }
            }
            Msg::Drm(source, system) => {
                if self.views.contains_key(&source) {
                    self.script(&drm::notice(source, &system));
                }
            }
            Msg::Cosmetic(source, names) => {
                let side = self.side.as_ref().map(|(_, view)| view);
                let view = if source == SIDE {
                    side
                } else {
                    self.views.get(&source)
                };
                // L'host è quello della vista, mai uno indicato dalla pagina.
                if let Some(view) = view
                    && let Some(host) = view
                        .url()
                        .ok()
                        .filter(|u| u.starts_with("https://"))
                        .and_then(|u| url::Url::parse(&u).ok())
                        .and_then(|u| u.host_str().map(|h| h.trim_end_matches('.').to_owned()))
                    && let Some((selectors, generic)) =
                        self.blocker.cosmetic(&host, names.as_deref())
                {
                    let _ = view.evaluate_script(&format!(
                        "window.__aegisHide?.({},{},{generic})",
                        json!(host),
                        json!(selectors)
                    ));
                }
            }
            Msg::SideFit(need) => {
                if let Some((_, view)) = &self.side
                    && self.side_zoom.is_none()
                    && need > 0.
                {
                    let scale = (layout::side_width(&self.insets) / (need + 16.)).clamp(0.5, 1.);
                    if scale < self.side_scale - 0.02 {
                        self.side_scale = scale;
                        let _ = view.zoom(scale);
                    }
                }
            }
            Msg::DragOut(source, url) => {
                if self.views.contains_key(&source) && pointer_at_edge(&self.win) {
                    self.spawn(self.mode == Mode::Private, &url);
                }
            }
            Msg::Progress(path, received, total) => {
                let Some(&key) = self.downloads.borrow().active.get(&path) else {
                    return;
                };
                self.script(&format!(
                    "downloadEvent({})",
                    json!({
                        "run": self.run, "key": key, "name": file_name(&path),
                        "path": path.to_string_lossy(), "state": DownloadState::Running,
                        "received": received, "total": total,
                    })
                ));
            }
            Msg::Update(event) => {
                let script = self.updater.handle(event, flow);
                self.script(&script);
            }
            Msg::Script(code) => self.script(&code),
            Msg::Passwords(event) => {
                let host = passwords::Host {
                    views: &self.views,
                    side: self.side.as_ref().map(|(_, view)| view),
                    current: self.current,
                    scale: self.win.scale_factor(),
                    proxy: &self.proxy,
                };
                if let Some(code) = self.passwords.event(event, &host) {
                    self.script(&code);
                }
            }
            Msg::Prewarm => self.prewarm(),
            Msg::Rules(rules) => {
                if self.rules.as_ref() != Some(&rules) {
                    self.rules = Some(rules.clone());
                    platform::set_rules(&self.dir.join("filters"), rules);
                }
            }
        }
    }
}

/// Vero se il puntatore è sul bordo della finestra o fuori da essa.
fn pointer_at_edge(win: &Window) -> bool {
    // Wayland non dice dove sono puntatore e finestra: tao risponde (0,0)
    // e ogni trascinamento sembrerebbe finire sul bordo.
    if !platform::pointer_known() {
        return false;
    }
    let (Ok(cursor), Ok(origin)) = (win.cursor_position(), win.outer_position()) else {
        return false;
    };
    let size = win.outer_size();
    let margin = 20.0 * win.scale_factor();
    let (x, y) = (
        cursor.x - f64::from(origin.x),
        cursor.y - f64::from(origin.y),
    );
    x < margin
        || y < margin
        || x > f64::from(size.width) - margin
        || y > f64::from(size.height) - margin
}

fn start(events: &EventLoop<Msg>) -> Result<App, Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = if args.iter().any(|a| a == "--private") {
        Mode::Private
    } else if args.iter().any(|a| a == "--window") {
        Mode::Window
    } else {
        Mode::Primary
    };
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let compact = compact_selected(&dir);
    let _ = COMPACT_ACTIVE.set(compact);
    platform::set_compact(compact);
    let builder = WindowBuilder::new()
        .with_title(if mode == Mode::Private {
            "AegisBrowser — Privata"
        } else {
            "AegisBrowser"
        })
        // Su macOS si tengono cornice e pulsanti di sistema.
        .with_decorations(cfg!(target_os = "macos"))
        .with_inner_size(LogicalSize::new(1240., 820.))
        .with_min_inner_size(LogicalSize::new(640., 460.));
    let win = builder.build(events)?;
    platform::prepare(&win);
    let proxy = events.create_proxy();
    let mut ui_ctx = WebContext::new(Some(dir.join("ui")));
    let ctx = WebContext::new(Some(dir.join("web")));
    let commands = proxy.clone();
    let html = toolbar_html(mode);
    let ui = WebViewBuilder::new_with_web_context(&mut ui_ctx)
        .with_bounds(full(&win))
        .with_incognito(mode == Mode::Private)
        .with_custom_protocol("aegis".into(), move |_, request| {
            let path = request.uri().path();
            // Oltre al documento, i file del traduttore locale.
            let (body, kind) = if path == "/" {
                (html.clone().into_bytes(), "text/html; charset=utf-8")
            } else {
                (
                    translation::asset(path).to_vec(),
                    "application/octet-stream",
                )
            };
            let found = !body.is_empty();
            wry::http::Response::builder()
                .status(if found { 200 } else { 404 })
                .header("content-type", kind)
                .header("content-security-policy", shell_page::CSP)
                .header("cache-control", "no-store")
                .body(std::borrow::Cow::Owned(body))
                .unwrap_or_default()
        })
        .with_url("aegis://localhost/")
        .with_navigation_handler(|s| shell_origin(&s))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            let _ = commands.send_event(Msg::Command(request.body().clone()));
        });
    let ui = platform::attach(ui, &win)?;
    platform::remember_shell(&ui);
    let blocker = Blocker::load(&dir);
    let scripts = blocker.clone();
    platform::set_script_policy(move |url| scripts.script_allowed(url));
    Ok(App {
        win,
        proxy,
        ui,
        ui_ctx,
        ctx,
        views: HashMap::new(),
        side: None,
        side_zoom: None,
        side_scale: 1.,
        style_mask: 0,
        pending_clear: Vec::new(),
        panel: None,
        spare: None,
        spare_pending: false,
        current: 0,
        insets: Layout::default(),
        saver: true,
        unsaved: HashSet::new(),
        waiting: args.iter().filter_map(|a| external(a)).collect(),
        blocker,
        shield: String::new(),
        rules: None,
        passwords: passwords::Passwords::new(&dir, mode == Mode::Private),
        dir,
        mode,
        sources: Vec::new(),
        downloads: Rc::default(),
        downloads_hooked: false,
        #[cfg(not(target_os = "linux"))]
        polls: HashMap::new(),
        updater: update::Updater::new(mode == Mode::Primary)?,
        run: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as u64),
    })
}

/// Senza una barra dei menu macOS non consegna Comando+C e Comando+V.
#[cfg(target_os = "macos")]
fn mac_menu() -> Option<muda::Menu> {
    use muda::{Menu, PredefinedMenuItem as Item, Submenu};
    let menu = Menu::new();
    let app = Submenu::with_items(
        "AegisBrowser",
        true,
        &[&Item::hide(None), &Item::separator(), &Item::quit(None)],
    )
    .ok()?;
    let edit = Submenu::with_items(
        "Modifica",
        true,
        &[
            &Item::undo(None),
            &Item::redo(None),
            &Item::separator(),
            &Item::cut(None),
            &Item::copy(None),
            &Item::paste(None),
            &Item::select_all(None),
        ],
    )
    .ok()?;
    menu.append_items(&[&app, &edit]).ok()?;
    menu.init_for_nsapp();
    Some(menu)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoopBuilder::<Msg>::with_user_event().build();
    let mut app = start(&events)?;
    if app.mode == Mode::Primary {
        let (blocker, dir, reply) = (app.blocker.clone(), app.dir.clone(), app.proxy.clone());
        std::thread::spawn(move || {
            blocker.update_lists(&dir);
            let rules = blocker.plain(&dir).map(|plain| rules::encode(&plain));
            let _ = reply.send_event(Msg::Rules(rules));
        });
    }
    #[cfg(target_os = "macos")]
    let mut menu = None;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            #[cfg(target_os = "macos")]
            Event::NewEvents(tao::event::StartCause::Init) => menu = mac_menu(),
            #[cfg(target_os = "macos")]
            Event::Opened { urls } => {
                for url in urls {
                    let _ = app.proxy.send_event(Msg::External(url.to_string()));
                }
            }
            // Una password copiata non resta negli appunti dopo la chiusura.
            Event::LoopDestroyed => app.passwords.close(),
            Event::UserEvent(message) => app.message(message, flow),
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => *flow = ControlFlow::Exit,
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    if app.panel.take().is_some() {
                        app.script("dismiss()");
                    }
                    app.layout();
                }
                _ => {}
            },
            _ => {}
        }
        #[cfg(target_os = "macos")]
        let _ = &menu;
    })
}

/// Modalità leggera scelta all'avvio di questo processo.
static COMPACT_ACTIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// La modalità leggera si attiva con un file: assente vuol dire GPU accesa.
/// La riserva costa un processo di WebKit: niente con la modalità leggera o
/// se al sistema resta poca memoria (Linux la dice in /proc/meminfo).
fn spare_allowed() -> bool {
    !COMPACT_ACTIVE.get().copied().unwrap_or(false) && memory_for_spare()
}

#[cfg(target_os = "linux")]
fn memory_for_spare() -> bool {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| available_kib(&text))
        .is_some_and(|kib| kib >= SPARE_MIN_KIB)
}

#[cfg(not(target_os = "linux"))]
fn memory_for_spare() -> bool {
    true
}

/// Almeno 1,5 GiB liberi per tenere pronta una vista in più.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const SPARE_MIN_KIB: u64 = 1536 * 1024;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn available_kib(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn compact_selected(dir: &Path) -> bool {
    cfg!(target_os = "linux") && dir.join("engine-compact").is_file()
}

fn compact_save(dir: &Path, on: bool) -> std::io::Result<()> {
    let flag = dir.join("engine-compact");
    if on {
        std::fs::write(flag, b"")
    } else if flag.exists() {
        std::fs::remove_file(flag)
    } else {
        Ok(())
    }
}

fn compact_status(dir: &Path, failed: bool) -> String {
    let active = COMPACT_ACTIVE.get().copied().unwrap_or(false);
    format!("engineStatus({active},{},{failed})", compact_selected(dir))
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Impossibile avviare AegisBrowser: {error}");
        std::process::exit(1);
    }
}

#[test]
fn repeated_downloads_keep_distinct_files_and_ids() {
    let dir = tempfile::tempdir().unwrap();
    let mut queue = DownloadQueue::default();
    let (a, first) = queue.start(dir.path(), "foto.png").unwrap();
    let (b, second) = queue.start(dir.path(), "foto.png").unwrap();
    assert_ne!(a, b);
    assert_ne!(first, second);
    assert!(queue.finish(None).is_none());
    assert!(queue.finish(Some(&dir.path().join("altra.png"))).is_none());
    assert_eq!(queue.finish(Some(&second)), Some((b, second)));
    assert_eq!(queue.finish(Some(&first)), Some((a, first.clone())));
    assert!(queue.finish(Some(&first)).is_none());
}

#[test]
fn duplicate_names_keep_the_real_extension() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("rust-1.80.0.tar.gz"), b"").unwrap();
    std::fs::write(dir.path().join("foto.v2.png"), b"").unwrap();
    let mut queue = DownloadQueue::default();
    let (_, a) = queue.start(dir.path(), "rust-1.80.0.tar.gz").unwrap();
    let (_, b) = queue.start(dir.path(), "foto.v2.png").unwrap();
    assert_eq!(a.file_name().unwrap(), "rust-1.80.0 (1).tar.gz");
    assert_eq!(b.file_name().unwrap(), "foto.v2 (1).png");
    assert_eq!(split_extension(".bashrc"), (".bashrc", ""));
}

#[test]
fn cancelled_download_is_found_by_key() {
    let dir = tempfile::tempdir().unwrap();
    let mut queue = DownloadQueue::default();
    let (key, path) = queue.start(dir.path(), "video.mp4").unwrap();
    assert_eq!(queue.path_of(key), Some(path));
    assert_eq!(queue.path_of(key + 1), None);
}

#[test]
fn reads_available_memory() {
    let text = "MemTotal:       16314000 kB\nMemFree:  1000 kB\nMemAvailable:    2048000 kB\n";
    assert_eq!(available_kib(text), Some(2_048_000));
    assert!(available_kib(text).unwrap() >= SPARE_MIN_KIB);
    assert_eq!(available_kib("MemTotal: 1 kB\n"), None);
    assert_eq!(available_kib("MemAvailable: tanti kB\n"), None);
}

#[test]
fn compact_flag_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    compact_save(dir.path(), true).unwrap();
    assert_eq!(compact_selected(dir.path()), cfg!(target_os = "linux"));
    compact_save(dir.path(), false).unwrap();
    compact_save(dir.path(), false).unwrap();
    assert!(!compact_selected(dir.path()));
}

#[test]
fn history_can_reveal_saved_files_only_inside_downloads() {
    let folder = tempfile::tempdir().unwrap();
    let saved = tempfile::NamedTempFile::new_in(folder.path()).unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    assert!(can_reveal(folder.path(), saved.path()));
    assert!(!can_reveal(folder.path(), outside.path()));
    assert!(!can_reveal(folder.path(), Path::new("relativo")));
    assert!(!can_reveal(folder.path(), &folder.path().join("mancante")));
    assert!(!can_reveal(folder.path(), folder.path()));
}
