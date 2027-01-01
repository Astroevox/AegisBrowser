//! Popup, blocco delle richieste, download e permessi.
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
use windows::core::{HSTRING, Interface, PWSTR, Result};
use wry::{WebView, WebViewExtWindows};

fn text(read: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    let mut value = PWSTR::null();
    read(&mut value)?;
    Ok(take_pwstr(value))
}

/// Il controllo di un popup, da passare al thread che risponde a WebView2.
pub struct Handle(ICoreWebView2);
// SAFETY: il puntatore viene solo trasportato; Wry lo usa di nuovo sul thread
// dell'interfaccia, dove è stato creato.
unsafe impl Send for Handle {}
impl Handle {
    pub fn new(view: &WebView) -> Self {
        Self(view.webview())
    }
    pub fn into_inner(self) -> ICoreWebView2 {
        self.0
    }
}

/// `window.close()` chiamato dalla pagina.
pub fn on_close_requested(view: &WebView, close: impl Fn() + 'static) -> Result<()> {
    let handler = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
        close();
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: il controllo possiede il gestore sul proprio thread.
    unsafe {
        view.webview()
            .add_WindowCloseRequested(&handler, &mut token)
    }
}

/// Tipo di risorsa con i nomi usati dalle liste di blocco. I documenti chiesti
/// qui sono riquadri: la navigazione principale non passa dal filtro.
fn kind(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "sub_frame",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_EVENT_SOURCE => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp_report",
        _ => "other",
    }
}

/// Stesso documento, a parte il frammento: la richiesta di rete non lo contiene.
fn same_document(a: &str, b: &str) -> bool {
    let bare = |url: &str| url.split('#').next().unwrap_or_default().len();
    a[..bare(a)] == b[..bare(b)]
}

/// Risponde 403 alle richieste per cui `blocked(richiesta, pagina, tipo)` è vero.
/// La navigazione principale non viene mai bloccata.
pub fn filter_requests(
    view: &WebView,
    blocked: impl Fn(&str, &str, &str) -> bool + 'static,
) -> Result<()> {
    let webview = view.webview();
    let page = Rc::new(RefCell::new(String::new()));
    let pending = Rc::new(Cell::new(0u64));
    let (top, started) = (page.clone(), pending.clone());
    let navigation = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut id = 0;
            // SAFETY: l'argomento vale per la durata di questa chiamata.
            unsafe {
                *top.borrow_mut() = text(|p| args.Uri(p))?;
                args.NavigationId(&mut id)?;
            }
            started.set(id);
        }
        Ok(())
    }));
    // Una navigazione annullata, o diventata un download, lascia aperta la pagina
    // di prima: le sue richieste devono tornare a contare per lei.
    let top = page.clone();
    let finished = NavigationCompletedEventHandler::create(Box::new(move |webview, args| {
        if let (Some(webview), Some(args)) = (webview, args) {
            let mut id = 0;
            // SAFETY: vista e argomento valgono per la durata di questa chiamata.
            unsafe {
                args.NavigationId(&mut id)?;
                if id == pending.get() {
                    *top.borrow_mut() = text(|p| webview.Source(p))?;
                }
            }
        }
        Ok(())
    }));
    // SAFETY: l'ambiente si ottiene dal controllo sul suo thread.
    let environment = unsafe { webview.cast::<ICoreWebView2_2>()?.Environment()? };
    let request = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: richiesta e risposta vivono solo in questa chiamata.
        unsafe {
            let uri = {
                let request = args.Request()?;
                text(|p| request.Uri(p))?
            };
            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            args.ResourceContext(&mut context)?;
            let page = page.borrow();
            let main =
                context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && same_document(&uri, &page);
            if !main && blocked(&uri, &page, kind(context)) {
                let response = environment.CreateWebResourceResponse(
                    None,
                    403,
                    &HSTRING::from("Blocked"),
                    &HSTRING::new(),
                )?;
                args.SetResponse(&response)?;
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: i gestori restano del controllo; i filtri coprono tutte le richieste.
    unsafe {
        webview.add_NavigationStarting(&navigation, &mut token)?;
        webview.add_NavigationCompleted(&finished, &mut token)?;
        webview.AddWebResourceRequestedFilter(
            &HSTRING::from("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        webview.add_WebResourceRequested(&request, &mut token)
    }
}

/// Cancella cookie e dati salvati dei siti chiusi. `hosts` sono le origini da
/// svuotare; `covers(dominio)` sceglie i cookie, che valgono per dominio.
pub fn clear_site_data(
    view: &WebView,
    hosts: &[String],
    covers: impl Fn(&str) -> bool + 'static,
) -> Result<()> {
    let webview = view.webview();
    for host in hosts {
        for scheme in ["https", "http"] {
            // Gli host arrivano già controllati: solo lettere, cifre, punti e trattini.
            if !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            {
                continue;
            }
            let params = format!(r#"{{"origin":"{scheme}://{host}","storageTypes":"all"}}"#);
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            // SAFETY: chiamata sul thread del controllo, che possiede il gestore.
            unsafe {
                webview.CallDevToolsProtocolMethod(
                    &HSTRING::from("Storage.clearDataForOrigin"),
                    &HSTRING::from(params),
                    &done,
                )?;
            }
        }
    }
    // SAFETY: gestore dei cookie del profilo, usato sul thread del controllo.
    unsafe {
        let manager = webview.cast::<ICoreWebView2_2>()?.CookieManager()?;
        let keep = manager.clone();
        let found = GetCookiesCompletedHandler::create(Box::new(move |result, list| {
            result?;
            let Some(list) = list else { return Ok(()) };
            let mut count = 0;
            list.Count(&mut count)?;
            for index in 0..count {
                let cookie = list.GetValueAtIndex(index)?;
                if covers(&text(|p| cookie.Domain(p))?) {
                    let _ = keep.DeleteCookie(&cookie);
                }
            }
            Ok(())
        }));
        manager.GetCookies(&HSTRING::new(), &found)
    }
}

/// Screenshot dell'intera pagina in PNG, fino a `max_height` pixel CSS di altezza.
/// `done` riceve il PNG in base64, o `None` se la pagina non si lascia catturare.
pub fn capture_page(
    view: &WebView,
    max_height: u32,
    done: impl FnOnce(Option<String>) + 'static,
) -> Result<()> {
    let webview = view.webview();
    let shoot = webview.clone();
    // Prima la misura del documento, poi la cattura oltre la parte visibile.
    let measured = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |result, json: String| {
            let size = result
                .ok()
                .and_then(|_| serde_json::from_str::<serde_json::Value>(&json).ok())
                .and_then(|v| {
                    let size = &v["cssContentSize"];
                    Some((size["width"].as_f64()?, size["height"].as_f64()?))
                })
                .filter(|(w, h)| *w >= 1. && *h >= 1.);
            let Some((width, height)) = size else {
                done(None);
                return Ok(());
            };
            let params = serde_json::json!({
                "format": "png",
                "captureBeyondViewport": true,
                "fromSurface": true,
                "clip": {
                    "x": 0, "y": 0, "scale": 1,
                    "width": width.min(8192.).ceil(),
                    "height": height.min(f64::from(max_height)).ceil(),
                },
            })
            .to_string();
            let done = Rc::new(Cell::new(Some(done)));
            let fail = done.clone();
            let shot = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |result, json: String| {
                    let data = result
                        .ok()
                        .and_then(|_| serde_json::from_str::<serde_json::Value>(&json).ok())
                        .and_then(|v| v["data"].as_str().map(str::to_owned));
                    if let Some(done) = done.take() {
                        done(data);
                    }
                    Ok(())
                },
            ));
            // SAFETY: chiamata sul thread del controllo, che possiede il gestore.
            let sent = unsafe {
                shoot.CallDevToolsProtocolMethod(
                    &HSTRING::from("Page.captureScreenshot"),
                    &HSTRING::from(params),
                    &shot,
                )
            };
            if sent.is_err()
                && let Some(done) = fail.take()
            {
                done(None);
            }
            Ok(())
        },
    ));
    // SAFETY: chiamata sul thread del controllo, che possiede il gestore.
    unsafe {
        webview.CallDevToolsProtocolMethod(
            &HSTRING::from("Page.getLayoutMetrics"),
            &HSTRING::from("{}"),
            &measured,
        )
    }
}

/// Cartella dei download del profilo WebView2.
pub fn download_folder(view: &WebView) -> Result<PathBuf> {
    let profile = profile(view)?;
    // SAFETY: lettura di una stringa del profilo sul suo thread.
    text(|p| unsafe { profile.DefaultDownloadFolderPath(p) }).map(PathBuf::from)
}

/// Ricarica senza cache: le risorse già in memoria passano di nuovo dal filtro.
pub fn hard_reload(view: &WebView) -> Result<()> {
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    // SAFETY: chiamata sul thread del controllo, che possiede il gestore.
    unsafe {
        view.webview().CallDevToolsProtocolMethod(
            &HSTRING::from("Page.reload"),
            &HSTRING::from(r#"{"ignoreCache":true}"#),
            &done,
        )
    }
}

/// JavaScript acceso o spento per ogni navigazione principale, secondo
/// `enabled(indirizzo)`. Il cambio vale per il documento che sta arrivando.
pub fn script_policy(view: &WebView, enabled: impl Fn(&str) -> bool + 'static) -> Result<()> {
    let handler = NavigationStartingEventHandler::create(Box::new(move |webview, args| {
        if let (Some(webview), Some(args)) = (webview, args) {
            // SAFETY: vista e argomento valgono per la durata di questa chiamata.
            unsafe {
                let uri = text(|p| args.Uri(p))?;
                let settings = webview.Settings()?;
                let want = enabled(&uri);
                let mut now = windows::core::BOOL::default();
                settings.IsScriptEnabled(&mut now)?;
                if now.as_bool() != want {
                    settings.SetIsScriptEnabled(want)?;
                }
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: il controllo possiede il gestore sul proprio thread.
    unsafe { view.webview().add_NavigationStarting(&handler, &mut token) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Download {
    pub key: u64,
    pub path: PathBuf,
    pub received: i64,
    pub total: i64,
    pub state: DownloadState,
    /// Connessioni in parallelo; 1 quando scarica il motore.
    pub connections: u32,
}

/// Download appena chiesto da una pagina e messo in attesa: chi lo riceve
/// decide con [`resolve_download`] se prenderlo o lasciarlo al motore.
#[derive(Debug, Clone)]
pub struct Starting {
    pub key: u64,
    pub uri: String,
    pub path: PathBuf,
    /// Dimensione dichiarata dal server, 0 se sconosciuta.
    pub total: i64,
    /// Cookie del profilo per quell'indirizzo, anche HttpOnly.
    pub cookie: String,
    pub referer: String,
    pub agent: String,
}

type Report = Rc<dyn Fn(Download)>;

/// Download in attesa di una decisione, con ciò che serve per proseguire.
struct Waiting {
    args: ICoreWebView2DownloadStartingEventArgs,
    deferral: ICoreWebView2Deferral,
    op: ICoreWebView2DownloadOperation,
    report: Report,
}

thread_local! {
    static ACTIVE: RefCell<HashMap<u64, ICoreWebView2DownloadOperation>> = RefCell::default();
    static WAITING: RefCell<HashMap<u64, Waiting>> = RefCell::default();
}
static NEXT: AtomicU64 = AtomicU64::new(1);

fn snapshot(key: u64, op: &ICoreWebView2DownloadOperation) -> Result<Download> {
    let mut received = 0;
    let mut total = 0;
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
    // SAFETY: l'operazione appartiene a questo thread; le uscite sono locali.
    let path = unsafe {
        op.BytesReceived(&mut received)?;
        // Il totale può mancare: il server non sempre lo dichiara.
        let _ = op.TotalBytesToReceive(&mut total);
        op.State(&mut state)?;
        if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            let _ = op.InterruptReason(&mut reason);
        }
        text(|p| op.ResultFilePath(p))?
    };
    Ok(Download {
        key,
        path: path.into(),
        received,
        total,
        state: match state {
            COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => DownloadState::Done,
            COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED
                if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED =>
            {
                DownloadState::Cancelled
            }
            COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => DownloadState::Failed,
            _ => DownloadState::Running,
        },
        connections: 1,
    })
}

/// Segue un download fatto dal motore, con una sola connessione.
fn watch(key: u64, op: &ICoreWebView2DownloadOperation, report: Report) -> Result<()> {
    ACTIVE.with(|a| a.borrow_mut().insert(key, op.clone()));
    let progress = report.clone();
    let last = Cell::new(Instant::now());
    let bytes = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
        if let Some(op) = op
            && last.get().elapsed() > Duration::from_millis(500)
        {
            last.set(Instant::now());
            progress(snapshot(key, &op)?);
        }
        Ok(())
    }));
    let finished = report.clone();
    let state = StateChangedEventHandler::create(Box::new(move |op, _| {
        if let Some(op) = op {
            let now = snapshot(key, &op)?;
            if now.state != DownloadState::Running {
                ACTIVE.with(|a| a.borrow_mut().remove(&key));
            }
            finished(now);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: l'operazione e i suoi eventi restano su questo thread.
    unsafe {
        op.add_BytesReceivedChanged(&bytes, &mut token)?;
        op.add_StateChanged(&state, &mut token)?;
        // Può essere già finito mentre aspettava la decisione.
        report(snapshot(key, op)?);
    }
    Ok(())
}

/// Cookie, agente e pagina di provenienza: il necessario per ripetere la richiesta.
fn starting(
    webview: &ICoreWebView2,
    key: u64,
    uri: String,
    path: PathBuf,
    total: i64,
    offer: Rc<dyn Fn(Starting)>,
) -> Result<()> {
    // SAFETY: il controllo appartiene a questo thread; le stringhe sono copiate.
    let (agent, referer, cookies) = unsafe {
        let agent = webview
            .Settings()?
            .cast::<ICoreWebView2Settings2>()
            .and_then(|s| text(|p| s.UserAgent(p)))
            .unwrap_or_default();
        let referer = text(|p| webview.Source(p)).unwrap_or_default();
        (
            agent,
            referer,
            webview.cast::<ICoreWebView2_2>()?.CookieManager()?,
        )
    };
    let target = HSTRING::from(uri.as_str());
    let handler = GetCookiesCompletedHandler::create(Box::new(move |result, list| {
        let mut cookie = Vec::new();
        if result.is_ok()
            && let Some(list) = list
        {
            let mut count = 0;
            // SAFETY: elenco immutabile letto nella sua callback.
            unsafe {
                list.Count(&mut count)?;
                for index in 0..count {
                    let item = list.GetValueAtIndex(index)?;
                    let name = text(|p| item.Name(p))?;
                    let value = text(|p| item.Value(p))?;
                    cookie.push(format!("{name}={value}"));
                }
            }
        }
        offer(Starting {
            key,
            uri,
            path,
            total,
            cookie: cookie.join("; "),
            referer,
            agent,
        });
        Ok(())
    }));
    // SAFETY: WebView2 trattiene il gestore fino alla risposta.
    unsafe { cookies.GetCookies(&target, &handler) }
}

/// Mostra un solo riquadro, quello della barra. I download http e https
/// restano in attesa e passano a `offer`; gli altri li fa subito il motore.
pub fn on_download(
    view: &WebView,
    report: impl Fn(Download) + 'static,
    offer: impl Fn(Starting) + 'static,
) -> Result<()> {
    let report: Report = Rc::new(report);
    let offer: Rc<dyn Fn(Starting)> = Rc::new(offer);
    let handler = DownloadStartingEventHandler::create(Box::new(move |sender, args| {
        let (Some(webview), Some(args)) = (sender, args) else {
            return Ok(());
        };
        // SAFETY: l'operazione, la richiesta e i loro eventi restano su questo thread.
        unsafe {
            args.SetHandled(true)?;
            let op = args.DownloadOperation()?;
            let key = NEXT.fetch_add(1, Ordering::Relaxed);
            let uri = text(|p| op.Uri(p))?;
            let path = PathBuf::from(text(|p| args.ResultFilePath(p))?);
            let mut total = 0;
            let _ = op.TotalBytesToReceive(&mut total);
            let mut first = snapshot(key, &op)?;
            first.path = path.clone();
            report(first);
            let web = uri.starts_with("https://") || uri.starts_with("http://");
            if !web {
                return watch(key, &op, report.clone());
            }
            WAITING.with(|w| {
                w.borrow_mut().insert(
                    key,
                    Waiting {
                        deferral: args.GetDeferral()?,
                        args: args.clone(),
                        op,
                        report: report.clone(),
                    },
                );
                Ok::<_, windows::core::Error>(())
            })?;
            if starting(&webview, key, uri, path, total, offer.clone()).is_err() {
                resolve_download(key, false);
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: il controllo possiede il gestore.
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_4>()?
            .add_DownloadStarting(&handler, &mut token)
    }
}

/// `take`: il motore rinuncia e il file lo scarica il chiamante. Altrimenti
/// il download prosegue nel motore come sempre.
pub fn resolve_download(key: u64, take: bool) {
    let Some(waiting) = WAITING.with(|w| w.borrow_mut().remove(&key)) else {
        return;
    };
    // SAFETY: stessa richiesta, stesso thread che l'ha ricevuta.
    unsafe {
        if take {
            let _ = waiting.args.SetCancel(true);
        } else {
            let _ = watch(key, &waiting.op, waiting.report);
        }
        let _ = waiting.deferral.Complete();
    }
}

pub fn cancel_download(key: u64) {
    if let Some(op) = ACTIVE.with(|a| a.borrow().get(&key).cloned()) {
        // SAFETY: stessa operazione, stesso thread.
        let _ = unsafe { op.Cancel() };
    }
}

#[derive(Debug, Clone)]
pub struct Permission {
    pub kind: i32,
    pub origin: String,
    pub allowed: bool,
}

fn profile(view: &WebView) -> Result<ICoreWebView2Profile4> {
    // SAFETY: Wry possiede il controllo e il chiamante è sul suo thread.
    unsafe { view.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

/// Imposta la destinazione nel profilo WebView2 senza intercettare il download.
pub fn set_download_folder(view: &WebView, dir: &std::path::Path) -> Result<()> {
    let profile = profile(view)?;
    // SAFETY: il profilo appartiene al thread della vista, la stringa vive per tutta la chiamata.
    unsafe { profile.SetDefaultDownloadFolderPath(&HSTRING::from(dir.as_os_str())) }
}

/// Le scelte salvate (consenti o blocca) del profilo di questa vista.
pub fn permissions(view: &WebView, done: impl FnOnce(Vec<Permission>) + 'static) -> Result<()> {
    let handler =
        GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |result, list| {
            let mut found = Vec::new();
            if result.is_ok()
                && let Some(list) = list
            {
                let mut count = 0;
                // SAFETY: indici di un elenco immutabile letto nella sua callback.
                unsafe {
                    list.Count(&mut count)?;
                    for index in 0..count {
                        let item = list.GetValueAtIndex(index)?;
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                        let mut state = COREWEBVIEW2_PERMISSION_STATE::default();
                        item.PermissionKind(&mut kind)?;
                        item.PermissionState(&mut state)?;
                        found.push(Permission {
                            kind: kind.0,
                            origin: text(|p| item.PermissionOrigin(p))?,
                            allowed: state == COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                        });
                    }
                }
            }
            done(found);
            Ok(())
        }));
    // SAFETY: WebView2 trattiene il gestore fino alla risposta.
    unsafe { profile(view)?.GetNonDefaultPermissionSettings(&handler) }
}

/// Torna a «chiedi» per quel permesso e quel sito.
pub fn reset_permission(
    view: &WebView,
    kind: i32,
    origin: &str,
    done: impl FnOnce() + 'static,
) -> Result<()> {
    let handler = SetPermissionStateCompletedHandler::create(Box::new(move |_| {
        done();
        Ok(())
    }));
    // SAFETY: stringa valida durante la chiamata, gestore trattenuto da COM.
    unsafe {
        profile(view)?.SetPermissionState(
            COREWEBVIEW2_PERMISSION_KIND(kind),
            &HSTRING::from(origin),
            COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
            &handler,
        )
    }
}

pub fn title(view: &WebView, into: &mut String) -> Result<()> {
    let webview = view.webview();
    // SAFETY: lettura sul thread del controllo.
    *into = text(|p| unsafe { webview.DocumentTitle(p) })?;
    Ok(())
}

/// Compilazione dei moduli integrata in WebView2 (indirizzi e contatti). Le
/// password nuove le salva Aegis; quelle già salvate da WebView2 restano usabili.
pub fn set_autofill(view: &WebView, on: bool) -> Result<()> {
    // SAFETY: impostazioni lette e scritte sul thread del controllo.
    unsafe {
        let settings = view
            .webview()
            .Settings()?
            .cast::<ICoreWebView2Settings4>()?;
        settings.SetIsPasswordAutosaveEnabled(false)?;
        settings.SetIsGeneralAutofillEnabled(on)
    }
}

/// Immagine JPEG di ciò che la pagina mostra ora.
pub fn capture(view: &WebView, done: impl FnOnce(Vec<u8>) + 'static) -> Result<()> {
    // SAFETY: il flusso in memoria vive finché la callback lo trattiene.
    let stream: IStream = unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true)? };
    let output = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        if result.is_ok() {
            done(read_stream(&output, 16 * 1024 * 1024)?);
        }
        Ok(())
    }));
    // SAFETY: WebView2 trattiene flusso e gestore fino alla risposta.
    unsafe {
        view.webview().CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
            &stream,
            &handler,
        )
    }
}

/// Tutto il flusso dall'inizio, fino a `limit` byte.
fn read_stream(stream: &IStream, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 65536];
    // SAFETY: lettura in un buffer locale della dimensione dichiarata.
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        while bytes.len() < limit {
            let mut read = 0u32;
            let status = stream.Read(
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                Some(&mut read),
            );
            if status.is_err() || read == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..read as usize]);
        }
    }
    Ok(bytes)
}

/// Icona del sito in PNG ogni volta che la pagina la cambia; vuota se non ce l'ha.
pub fn on_favicon(view: &WebView, changed: impl Fn(Vec<u8>) + 'static) -> Result<()> {
    let changed = Rc::new(changed);
    let handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
        let Some(webview) = sender else {
            return Ok(());
        };
        let done = changed.clone();
        let reply = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
            let bytes = match (result, stream) {
                (Ok(()), Some(stream)) => read_stream(&stream, 256 * 1024).unwrap_or_default(),
                _ => Vec::new(),
            };
            done(bytes);
            Ok(())
        }));
        // SAFETY: il controllo appartiene a questo thread e trattiene il gestore.
        unsafe {
            webview
                .cast::<ICoreWebView2_15>()?
                .GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &reply)
        }
    }));
    let mut token = 0;
    // SAFETY: il controllo possiede il gestore.
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_15>()?
            .add_FaviconChanged(&handler, &mut token)
    }
}
