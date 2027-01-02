//! Ciò che cambia tra un sistema e l'altro: contenitore delle viste e blocco
//! delle richieste dentro il motore.
use std::sync::atomic::{AtomicBool, Ordering};
use tao::window::Window;
use wry::{WebView, WebViewBuilder};

/// Vero da quando il motore ha accettato le regole.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Modalità leggera: le viste create da qui in poi non usano la GPU (Linux).
static COMPACT: AtomicBool = AtomicBool::new(false);

pub fn set_compact(on: bool) {
    COMPACT.store(on, Ordering::Relaxed);
}

/// Vero se il sistema comunica la posizione del puntatore sullo schermo.
pub fn pointer_known() -> bool {
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;
        !gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkWaylandDisplay")
    }
    #[cfg(not(target_os = "linux"))]
    true
}

/// Impronta delle regole compilate per ultime, accanto all'archivio di WebKit.
/// Se le regole non cambiano si carica la versione già compilata: compilarle
/// di nuovo a ogni avvio teneva la CPU al massimo per qualche secondo.
#[cfg_attr(windows, allow(dead_code))]
mod compiled {
    use sha2::{Digest, Sha256};
    use std::path::Path;

    const MARK: &str = "aegis.sha256";

    pub fn digest(rules: &str) -> String {
        Sha256::digest(rules.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
    pub fn same(cache: &Path, digest: &str) -> bool {
        std::fs::read_to_string(cache.join(MARK)).is_ok_and(|d| d.trim() == digest)
    }
    /// Prima di compilare: un'interruzione non lascia un'impronta sbagliata.
    pub fn forget(cache: &Path) {
        let _ = std::fs::remove_file(cache.join(MARK));
    }
    pub fn remember(cache: &Path, digest: &str) {
        let _ = std::fs::create_dir_all(cache);
        let _ = std::fs::write(cache.join(MARK), digest);
    }
}

/// `allowed(indirizzo)` decide se la pagina principale può eseguire JavaScript.
/// Gli script della vista restano sempre permessi.
pub fn set_script_policy(allowed: impl Fn(&str) -> bool + 'static) {
    #[cfg(target_os = "linux")]
    system::set_script_policy(allowed);
    #[cfg(target_os = "macos")]
    wry::set_script_policy(allowed);
    #[cfg(windows)]
    drop(allowed);
}

/// Letto solo dalla diagnostica della CI.
#[cfg_attr(not(feature = "qa"), allow(dead_code))]
pub fn blocking() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Fa ricalcolare il layout del contenitore delle viste, come succede quando il
/// gestore delle finestre ingrandisce o ridisegna la finestra. Solo diagnostica.
#[cfg(feature = "qa")]
pub fn relayout() {
    #[cfg(target_os = "linux")]
    system::relayout();
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use gtk::prelude::*;
    use std::{
        cell::{Cell, RefCell},
        ffi::CString,
        path::{Path, PathBuf},
        ptr,
        rc::Rc,
        time::{Duration, Instant},
    };
    use webkit2gtk::{
        WebViewExt as _,
        glib::{self, translate::ToGlibPtr},
    };
    use webkit2gtk_sys as ffi;
    use wry::{WebViewBuilderExtUnix, WebViewExtUnix};

    /// Decide se la pagina all'indirizzo dato può eseguire JavaScript.
    type Policy = Box<dyn Fn(&str) -> bool>;

    thread_local! {
        static FIXED: RefCell<Option<gtk::Fixed>> = const { RefCell::new(None) };
        static VIEWS: RefCell<Vec<webkit2gtk::UserContentManager>> = const { RefCell::new(Vec::new()) };
        static FILTER: RefCell<*mut ffi::WebKitUserContentFilter> = const { RefCell::new(ptr::null_mut()) };
        static SCRIPTS: RefCell<Option<Policy>> = const { RefCell::new(None) };
        /// La vista della barra: menu e suggerimenti usano il suo processo.
        static SHELL: RefCell<Option<webkit2gtk::WebView>> = const { RefCell::new(None) };
        /// Download in corso per percorso finale: servono per annullarli.
        static DOWNLOADS: RefCell<std::collections::HashMap<PathBuf, webkit2gtk::Download>> = RefCell::default();
    }

    /// Le viste stanno in un `Fixed` dentro una finestra di scorrimento, che non
    /// gli permette di imporre una dimensione minima alla finestra.
    pub fn prepare(window: &Window) {
        use tao::platform::unix::WindowExtUnix;
        let fixed = gtk::Fixed::new();
        let hold = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        hold.set_policy(gtk::PolicyType::External, gtk::PolicyType::External);
        hold.add(&fixed);
        if let Some(vbox) = window.default_vbox() {
            vbox.pack_start(&hold, true, true, 0);
            hold.show_all();
        }
        FIXED.with(|slot| *slot.borrow_mut() = Some(fixed));
    }

    #[cfg(feature = "qa")]
    pub fn relayout() {
        FIXED.with(|slot| {
            if let Some(fixed) = slot.borrow().as_ref() {
                fixed.queue_resize();
            }
        });
    }

    pub fn attach(builder: WebViewBuilder<'_>, _window: &Window) -> wry::Result<WebView> {
        let fixed = FIXED
            .with(|slot| slot.borrow().clone())
            .ok_or(wry::Error::UnsupportedWindowHandle)?;
        let view = builder.build_gtk(&fixed)?;
        // WebKitGTK scarica da sé solo gli allegati: un file che non sa mostrare
        // verrebbe ignorato in silenzio. Come negli altri browser, si scarica.
        view.webview().connect_decide_policy(|_, decision, kind| {
            use webkit2gtk::{
                PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision,
                ResponsePolicyDecisionExt,
            };
            if kind != PolicyDecisionType::Response
                || decision
                    .downcast_ref::<ResponsePolicyDecision>()
                    .is_none_or(|r| r.is_mime_type_supported())
            {
                return false;
            }
            decision.download();
            true
        });
        // JavaScript per sito: la scelta parte prima che arrivi il documento nuovo.
        view.webview().connect_load_changed(|webview, event| {
            use webkit2gtk::{LoadEvent, SettingsExt};
            if !matches!(event, LoadEvent::Started | LoadEvent::Redirected) {
                return;
            }
            let Some(uri) = webview.uri() else { return };
            let allowed = SCRIPTS.with(|slot| slot.borrow().as_ref().is_none_or(|f| f(&uri)));
            if let Some(settings) = webkit2gtk::WebViewExt::settings(webview)
                && settings.enables_javascript_markup() != allowed
            {
                settings.set_enable_javascript_markup(allowed);
            }
        });
        // API dei contenuti protetti: con Widevine fornito dal sistema funzionano,
        // altrimenti il sito lo chiede, riceve un rifiuto e Aegis propone un altro browser.
        if let Some(settings) = webkit2gtk::WebViewExt::settings(&view.webview()) {
            use webkit2gtk::SettingsExt;
            settings.set_enable_encrypted_media(true);
        }
        if COMPACT.load(Ordering::Relaxed) {
            use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt};
            if let Some(settings) = webkit2gtk::WebViewExt::settings(&view.webview()) {
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            }
        }
        Ok(view)
    }

    pub fn remember_shell(view: &WebView) {
        SHELL.with(|slot| *slot.borrow_mut() = Some(view.webview()));
    }

    /// WebKitGTK ha un suo resolver nel processo di rete: gli si chiede il nome.
    pub fn prefetch_dns(view: Option<&WebView>, host: &str) {
        use webkit2gtk::WebContextExt;
        if let Some(context) = view.and_then(|v| v.webview().context()) {
            context.prefetch_dns(host);
        }
    }

    /// Menu, anteprime e suggerimenti nel processo della barra: una vista nuova
    /// non avvia un processo WebKit a ogni apertura.
    pub fn panel_builder(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
        match SHELL.with(|slot| slot.borrow().clone()) {
            Some(shell) => builder.with_related_view(shell),
            None => builder,
        }
    }

    pub fn set_script_policy(allowed: impl Fn(&str) -> bool + 'static) {
        SCRIPTS.with(|slot| *slot.borrow_mut() = Some(Box::new(allowed)));
    }

    /// Annulla un download in corso. Falso se WebKit non lo conosce più.
    pub fn cancel_download(path: &Path) -> bool {
        use webkit2gtk::DownloadExt;
        DOWNLOADS
            .with(|map| map.borrow_mut().remove(path))
            .map(|download| download.cancel())
            .is_some()
    }

    /// Cancella cookie e dati salvati dei siti per cui `covers(dominio)` è vero.
    /// WebKitGTK raggruppa i dati per dominio registrabile.
    pub fn clear_sites(view: &WebView, covers: impl Fn(&str) -> bool + 'static) {
        use webkit2gtk::{
            WebContextExt, WebsiteDataManagerExt, WebsiteDataManagerExtManual, WebsiteDataTypes,
        };
        let Some(manager) = view
            .webview()
            .context()
            .and_then(|context| context.website_data_manager())
        else {
            return;
        };
        let keep = manager.clone();
        manager.fetch(
            WebsiteDataTypes::ALL,
            None::<&gtk::gio::Cancellable>,
            move |found| {
                let Ok(found) = found else { return };
                let victims: Vec<_> = found
                    .into_iter()
                    .filter(|data| data.name().is_some_and(|name| covers(&name)))
                    .collect();
                if victims.is_empty() {
                    return;
                }
                let refs: Vec<&webkit2gtk::WebsiteData> = victims.iter().collect();
                keep.remove(
                    WebsiteDataTypes::ALL,
                    &refs,
                    None::<&gtk::gio::Cancellable>,
                    |_| {},
                );
            },
        );
    }

    /// Immagine della parte visibile della pagina, in PNG largo al massimo 480 px.
    pub fn snapshot(view: &WebView, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        use webkit2gtk::{SnapshotOptions, SnapshotRegion};
        view.webview().snapshot(
            SnapshotRegion::Visible,
            SnapshotOptions::NONE,
            None::<&gtk::gio::Cancellable>,
            move |result| done(result.ok().and_then(|surface| png(&surface))),
        );
    }

    fn png(surface: &gtk::cairo::Surface) -> Option<Vec<u8>> {
        use gtk::cairo::{Context, Format, ImageSurface};
        let source = ImageSurface::try_from(surface.clone()).ok()?;
        let (width, height) = (f64::from(source.width()), f64::from(source.height()));
        if width < 1. || height < 1. {
            return None;
        }
        let scale = (480. / width).min(1.);
        let target = ImageSurface::create(
            Format::Rgb24,
            (width * scale).round().max(1.) as i32,
            (height * scale).round().max(1.) as i32,
        )
        .ok()?;
        let context = Context::new(&target).ok()?;
        context.scale(scale, scale);
        context.set_source_surface(&source, 0., 0.).ok()?;
        context.paint().ok()?;
        drop(context);
        let mut out = Vec::new();
        target.write_to_png(&mut out).ok()?;
        Some(out)
    }

    /// Screenshot dell'intera pagina a piena risoluzione, tagliato a `max_height`.
    /// Oltre i 32767 pixel cairo non crea la superficie e WebKit fallisce: allora
    /// la pagina si scorre e si compone a pezzi.
    pub fn capture_page(
        view: &WebView,
        max_height: u32,
        done: impl FnOnce(Option<Vec<u8>>) + 'static,
    ) {
        use webkit2gtk::{SnapshotOptions, SnapshotRegion};
        let web = view.webview();
        let retry = web.clone();
        web.snapshot(
            SnapshotRegion::FullDocument,
            SnapshotOptions::NONE,
            None::<&gtk::gio::Cancellable>,
            move |result| match result.ok().and_then(|s| full_png(&s, max_height)) {
                Some(png) => done(Some(png)),
                None => stitch(retry, max_height, Box::new(done)),
            },
        );
    }

    /// Esegue uno script nella pagina e passa il risultato in JSON.
    fn page_json(
        web: &webkit2gtk::WebView,
        script: &str,
        then: impl FnOnce(Option<serde_json::Value>) + 'static,
    ) {
        use javascriptcore::ValueExt as _;
        web.run_javascript(script, None::<&gtk::gio::Cancellable>, move |result| {
            then(
                result
                    .ok()
                    .and_then(|r| r.js_value())
                    .and_then(|v| v.to_json(0))
                    .and_then(|text| serde_json::from_str(&text).ok()),
            )
        });
    }

    /// Chi riceve il PNG finito, o `None` se la cattura non riesce.
    type Shot = Box<dyn FnOnce(Option<Vec<u8>>)>;

    /// Stato della cattura a pezzi.
    struct Stitch {
        web: webkit2gtk::WebView,
        /// Altezza da catturare e altezza visibile, in pixel CSS.
        total: f64,
        view: f64,
        width: f64,
        restore: f64,
        /// Pixel dell'immagine per pixel CSS, letto dal primo pezzo.
        scale: f64,
        target: Option<gtk::cairo::ImageSurface>,
        done: Option<Shot>,
    }

    fn stitch(web: webkit2gtk::WebView, max_height: u32, done: Shot) {
        let measure = web.clone();
        page_json(
            &measure,
            "[scrollY, innerHeight, document.documentElement.scrollHeight, innerWidth]",
            move |value| {
                let metrics: Option<Vec<f64>> = value.and_then(|v| {
                    v.as_array()
                        .map(|a| a.iter().filter_map(|x| x.as_f64()).collect())
                });
                let Some([restore, view, height, width]) = metrics.as_deref().map(|m| {
                    let mut out = [0.; 4];
                    for (slot, value) in out.iter_mut().zip(m) {
                        *slot = *value;
                    }
                    out
                }) else {
                    return done(None);
                };
                if view < 1. || width < 1. || height < 1. {
                    return done(None);
                }
                let state = Rc::new(RefCell::new(Stitch {
                    web,
                    total: height.min(f64::from(max_height)),
                    view,
                    width,
                    restore,
                    scale: 1.,
                    target: None,
                    done: Some(done),
                }));
                slice(state, 0.);
            },
        );
    }

    /// Scorre fino a `y`, aspetta il disegno e cattura la parte visibile.
    fn slice(state: Rc<RefCell<Stitch>>, y: f64) {
        let web = state.borrow().web.clone();
        // Dal secondo pezzo testate e barre fisse si nascondono: non si ripetono.
        let hide = if y > 0. {
            "if(!window.__aegisShot){window.__aegisShot=[];for(const e of document.querySelectorAll('body *')){\
             const p=getComputedStyle(e).position;if(p==='fixed'||p==='sticky'){\
             __aegisShot.push([e,e.style.visibility]);e.style.visibility='hidden'}}}"
        } else {
            ""
        };
        page_json(
            &web,
            &format!("{hide};scrollTo(0,{y});scrollY"),
            move |value| {
                let Some(top) = value.and_then(|v| v.as_f64()) else {
                    return finish(&state, false);
                };
                glib::timeout_add_local_once(Duration::from_millis(250), move || {
                    use webkit2gtk::{SnapshotOptions, SnapshotRegion};
                    let web = state.borrow().web.clone();
                    web.snapshot(
                        SnapshotRegion::Visible,
                        SnapshotOptions::NONE,
                        None::<&gtk::gio::Cancellable>,
                        move |result| {
                            let painted =
                                result.ok().and_then(|surface| paint(&state, &surface, top));
                            let (next, total) = {
                                let s = state.borrow();
                                (top + s.view, s.total)
                            };
                            match painted {
                                None => finish(&state, false),
                                Some(()) if next >= total || next <= y => finish(&state, true),
                                Some(()) => slice(state, next),
                            }
                        },
                    );
                });
            },
        );
    }

    fn paint(state: &Rc<RefCell<Stitch>>, surface: &gtk::cairo::Surface, top: f64) -> Option<()> {
        use gtk::cairo::{Context, Format, ImageSurface};
        let source = ImageSurface::try_from(surface.clone()).ok()?;
        let mut s = state.borrow_mut();
        if s.target.is_none() {
            s.scale = f64::from(source.width()) / s.width;
            let height = (s.total * s.scale).round().max(1.) as i32;
            s.target = Some(ImageSurface::create(Format::Rgb24, source.width(), height).ok()?);
        }
        let target = s.target.as_ref()?;
        let context = Context::new(target).ok()?;
        context
            .set_source_surface(&source, 0., (top * s.scale).round())
            .ok()?;
        context.paint().ok()?;
        Some(())
    }

    /// Rimette la pagina com'era e consegna l'immagine.
    fn finish(state: &Rc<RefCell<Stitch>>, ok: bool) {
        let (web, restore, done, target) = {
            let mut s = state.borrow_mut();
            (s.web.clone(), s.restore, s.done.take(), s.target.take())
        };
        page_json(
            &web,
            &format!(
                "for(const [e,v] of window.__aegisShot||[])e.style.visibility=v;\
                 delete window.__aegisShot;scrollTo(0,{restore});1"
            ),
            |_| {},
        );
        let png = target.filter(|_| ok).and_then(|target| {
            let mut out = Vec::new();
            target.write_to_png(&mut out).ok()?;
            Some(out)
        });
        if let Some(done) = done {
            done(png);
        }
    }

    fn full_png(surface: &gtk::cairo::Surface, max_height: u32) -> Option<Vec<u8>> {
        use gtk::cairo::{Context, Format, ImageSurface};
        let source = ImageSurface::try_from(surface.clone()).ok()?;
        let (width, height) = (source.width(), source.height());
        if width < 1 || height < 1 {
            return None;
        }
        let height = height.min(i32::try_from(max_height).unwrap_or(i32::MAX));
        let target = ImageSurface::create(Format::Rgb24, width, height).ok()?;
        let context = Context::new(&target).ok()?;
        context.set_source_surface(&source, 0., 0.).ok()?;
        context.paint().ok()?;
        drop(context);
        let mut out = Vec::new();
        target.write_to_png(&mut out).ok()?;
        Some(out)
    }

    /// Avanzamento vero dei download: byte ricevuti e totale annunciato dal
    /// server. I gestori valgono per tutto il contesto: si chiama una volta.
    pub fn watch_downloads(view: &WebView, report: impl Fn(PathBuf, u64, u64) + 'static) {
        use webkit2gtk::{DownloadExt, URIResponseExt, WebContextExt};
        let Some(context) = view.webview().context() else {
            return;
        };
        let report = Rc::new(report);
        context.connect_download_started(move |_, download| {
            #[cfg(feature = "qa")]
            eprintln!("Aegis qa: download avviato da WebKit");
            // Finito o fallito: non si può più annullare.
            let forget = |download: &webkit2gtk::Download| {
                if let Some(uri) = download.destination()
                    && let Ok((path, _)) = glib::filename_from_uri(&uri)
                {
                    DOWNLOADS.with(|map| map.borrow_mut().remove(&path));
                }
            };
            download.connect_finished(forget);
            download.connect_failed(move |download, _| forget(download));
            let report = report.clone();
            let last = Cell::new(None::<Instant>);
            download.connect_received_data(move |download, _| {
                // Al massimo due aggiornamenti al secondo per download.
                if last
                    .get()
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(450))
                {
                    return;
                }
                last.set(Some(Instant::now()));
                let Some(uri) = download.destination() else {
                    return;
                };
                let Ok((path, _)) = glib::filename_from_uri(&uri) else {
                    return;
                };
                DOWNLOADS.with(|map| {
                    map.borrow_mut()
                        .entry(path.clone())
                        .or_insert_with(|| download.clone());
                });
                let total = download.response().map_or(0, |r| r.content_length());
                report(path, download.received_data_length(), total);
            });
        });
    }

    /// Applica alla vista le regole già compilate, e quelle che arriveranno.
    pub fn filter_view(view: &WebView) {
        let Some(manager) = view.webview().user_content_manager() else {
            return;
        };
        FILTER.with(|filter| {
            let filter = *filter.borrow();
            if !filter.is_null() {
                // SAFETY: puntatori validi, usati solo sul thread di GTK.
                unsafe {
                    ffi::webkit_user_content_manager_add_filter(manager.to_glib_none().0, filter)
                }
            }
        });
        VIEWS.with(|views| views.borrow_mut().push(manager));
    }

    /// Una richiesta di regole: serve a ricompilare se il caricamento fallisce.
    struct Job {
        rules: String,
        cache: PathBuf,
        digest: String,
    }

    /// Compila e salva nell'archivio di WebKit. Prende possesso di store e job.
    unsafe fn compile(store: *mut ffi::WebKitUserContentFilterStore, job: Box<Job>) {
        compiled::forget(&job.cache);
        let bytes = glib::Bytes::from(job.rules.as_bytes());
        // SAFETY: store valido; il job torna a `saved` e lì viene liberato.
        unsafe {
            ffi::webkit_user_content_filter_store_save(
                store,
                c"aegis".as_ptr(),
                bytes.to_glib_none().0,
                ptr::null_mut(),
                Some(saved),
                Box::into_raw(job).cast(),
            );
        }
    }

    unsafe extern "C" fn loaded(
        store: *mut webkit2gtk::glib::gobject_ffi::GObject,
        result: *mut webkit2gtk::gio::ffi::GAsyncResult,
        data: glib::ffi::gpointer,
    ) {
        // SAFETY: `data` è il job creato in `set_rules`.
        let job = unsafe { Box::from_raw(data.cast::<Job>()) };
        let mut error = ptr::null_mut();
        // SAFETY: richiamata da WebKit con lo store della richiesta.
        let filter = unsafe {
            ffi::webkit_user_content_filter_store_load_finish(store.cast(), result, &mut error)
        };
        if !error.is_null() {
            // SAFETY: errore restituito da GLib e non ancora liberato.
            unsafe { glib::ffi::g_error_free(error) };
        }
        if filter.is_null() {
            // Archivio mancante o di un'altra versione di WebKit: si ricompila.
            // SAFETY: lo store passa alla compilazione, che lo libera.
            unsafe { compile(store.cast(), job) };
            return;
        }
        // SAFETY: lo store è stato creato per questa sola richiesta.
        unsafe { glib::gobject_ffi::g_object_unref(store) };
        eprintln!("Aegis: blocco attivo (regole già compilate)");
        install(filter);
    }

    unsafe extern "C" fn saved(
        store: *mut webkit2gtk::glib::gobject_ffi::GObject,
        result: *mut webkit2gtk::gio::ffi::GAsyncResult,
        data: glib::ffi::gpointer,
    ) {
        // SAFETY: `data` è il job passato a `compile`.
        let job = unsafe { Box::from_raw(data.cast::<Job>()) };
        let mut error = ptr::null_mut();
        // SAFETY: richiamata da WebKit con lo store della richiesta.
        let filter = unsafe {
            ffi::webkit_user_content_filter_store_save_finish(store.cast(), result, &mut error)
        };
        // SAFETY: lo store è stato creato per questa sola richiesta.
        unsafe { glib::gobject_ffi::g_object_unref(store) };
        if filter.is_null() {
            eprintln!("Aegis: regole di blocco rifiutate da WebKit");
            if !error.is_null() {
                // SAFETY: errore restituito da GLib e non ancora liberato.
                unsafe { glib::ffi::g_error_free(error) };
            }
            return;
        }
        compiled::remember(&job.cache, &job.digest);
        eprintln!("Aegis: blocco attivo (regole compilate)");
        install(filter);
    }

    fn install(filter: *mut ffi::WebKitUserContentFilter) {
        ACTIVE.store(!filter.is_null(), Ordering::Relaxed);
        let old = FILTER.with(|slot| slot.replace(filter));
        VIEWS.with(|views| {
            for manager in views.borrow().iter() {
                // SAFETY: gestori e filtro validi sul thread di GTK.
                unsafe {
                    let manager = manager.to_glib_none().0;
                    ffi::webkit_user_content_manager_remove_all_filters(manager);
                    if !filter.is_null() {
                        ffi::webkit_user_content_manager_add_filter(manager, filter);
                    }
                }
            }
        });
        if !old.is_null() {
            // SAFETY: nessun gestore usa più il filtro precedente.
            unsafe { ffi::webkit_user_content_filter_unref(old) };
        }
    }

    /// Compila le regole (in secondo piano, dentro WebKit). `None` le toglie.
    pub fn set_rules(cache: &Path, rules: Option<String>) {
        let Some(rules) = rules else {
            install(ptr::null_mut());
            return;
        };
        let Ok(path) = CString::new(cache.to_string_lossy().as_bytes()) else {
            return;
        };
        let digest = compiled::digest(&rules);
        let same = compiled::same(cache, &digest);
        let job = Box::new(Job {
            rules,
            cache: cache.to_path_buf(),
            digest,
        });
        // SAFETY: stringhe terminate da zero; store e job passano alle richiamate.
        unsafe {
            let store = ffi::webkit_user_content_filter_store_new(path.as_ptr());
            if same {
                ffi::webkit_user_content_filter_store_load(
                    store,
                    c"aegis".as_ptr(),
                    ptr::null_mut(),
                    Some(loaded),
                    Box::into_raw(job).cast(),
                );
            } else {
                compile(store, job);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use block2::RcBlock;
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_foundation::{NSError, NSString, NSURL};
    use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKUserContentController};
    use std::{cell::RefCell, path::Path};
    use wry::WebViewExtMacOS;

    thread_local! {
        static VIEWS: RefCell<Vec<Retained<WKUserContentController>>> = const { RefCell::new(Vec::new()) };
        static FILTER: RefCell<Option<Retained<WKContentRuleList>>> = const { RefCell::new(None) };
    }

    pub fn prepare(_window: &Window) {}

    pub fn attach(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
        builder.build_as_child(window)
    }

    /// Su macOS WebKit non ha un modo pubblico per dare a una vista il processo di un'altra.
    pub fn remember_shell(_view: &WebView) {}

    /// WebKit usa il resolver del sistema: una risoluzione anticipata ne riempie la cache.
    pub fn prefetch_dns(_view: Option<&WebView>, host: &str) {
        crate::address::resolve_later(host);
    }
    pub fn panel_builder(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
        builder
    }

    /// Su macOS il download appartiene a wry: non c'è un oggetto da annullare.
    pub fn cancel_download(_path: &std::path::Path) -> bool {
        false
    }

    /// Cancella cookie e dati salvati dei siti per cui `covers(dominio)` è vero.
    /// WebKit raggruppa i dati per dominio registrabile (`displayName`).
    pub fn clear_sites(view: &WebView, covers: impl Fn(&str) -> bool + 'static) {
        use objc2_foundation::NSArray;
        use objc2_web_kit::{WKWebsiteDataRecord, WKWebsiteDataStore};
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        // SAFETY: oggetti WebKit validi, usati sul thread principale.
        unsafe {
            let store = view.webview().configuration().websiteDataStore();
            let types = WKWebsiteDataStore::allWebsiteDataTypes(main);
            let keep = (store.clone(), types.clone());
            let found = RcBlock::new(
                move |records: std::ptr::NonNull<NSArray<WKWebsiteDataRecord>>| {
                    let records = records.as_ref();
                    let victims: Vec<Retained<WKWebsiteDataRecord>> = records
                        .iter()
                        .filter(|record| covers(&record.displayName().to_string()))
                        .collect();
                    if victims.is_empty() {
                        return;
                    }
                    let list = NSArray::from_retained_slice(&victims);
                    let done = RcBlock::new(|| {});
                    keep.0
                        .removeDataOfTypes_forDataRecords_completionHandler(&keep.1, &list, &done);
                },
            );
            store.fetchDataRecordsOfTypes_completionHandler(&types, &found);
        }
    }

    /// Immagine della parte visibile della pagina, in PNG largo 480 px.
    pub fn snapshot(view: &WebView, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
        use objc2_foundation::{NSDictionary, NSNumber};
        use objc2_web_kit::WKSnapshotConfiguration;
        let Some(main) = MainThreadMarker::new() else {
            return done(None);
        };
        let done = std::cell::Cell::new(Some(done));
        let block = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            // SAFETY: immagine valida per la durata della richiamata.
            let png = unsafe { image.as_ref() }.and_then(|image| unsafe {
                let tiff = image.TIFFRepresentation()?;
                let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
                rep.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
                .map(|data| data.to_vec())
            });
            if let Some(done) = done.take() {
                done(png);
            }
        });
        // SAFETY: chiamate sul thread principale con oggetti WebKit validi.
        unsafe {
            let config = WKSnapshotConfiguration::new(main);
            config.setSnapshotWidth(Some(&NSNumber::new_f64(480.)));
            view.webview()
                .takeSnapshotWithConfiguration_completionHandler(Some(&config), &block);
        }
    }

    /// Screenshot dell'intera pagina: WebKit crea un PDF di tutto il contenuto,
    /// che diventa un PNG alla risoluzione della pagina.
    pub fn capture_page(
        view: &WebView,
        _max_height: u32,
        done: impl FnOnce(Option<Vec<u8>>) + 'static,
    ) {
        use objc2::AnyThread;
        use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
        use objc2_foundation::{NSData, NSDictionary};
        use objc2_web_kit::WKPDFConfiguration;
        let Some(main) = MainThreadMarker::new() else {
            return done(None);
        };
        let done = std::cell::Cell::new(Some(done));
        let block = RcBlock::new(move |pdf: *mut NSData, _: *mut NSError| {
            // SAFETY: dati validi per la durata della richiamata.
            let png = unsafe { pdf.as_ref() }.and_then(|pdf| unsafe {
                let image = NSImage::initWithData(NSImage::alloc(), pdf)?;
                let tiff = image.TIFFRepresentation()?;
                let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
                rep.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
                .map(|data| data.to_vec())
            });
            if let Some(done) = done.take() {
                done(png);
            }
        });
        // SAFETY: chiamate sul thread principale con oggetti WebKit validi.
        unsafe {
            let config = WKPDFConfiguration::new(main);
            view.webview()
                .createPDFWithConfiguration_completionHandler(Some(&config), &block);
        }
    }

    pub fn filter_view(view: &WebView) {
        let controller = view.manager();
        FILTER.with(|filter| {
            if let Some(filter) = filter.borrow().as_ref() {
                // SAFETY: oggetti WebKit usati sul thread principale.
                unsafe { controller.addContentRuleList(filter) }
            }
        });
        VIEWS.with(|views| views.borrow_mut().push(controller));
    }

    fn install(filter: Option<Retained<WKContentRuleList>>) {
        ACTIVE.store(filter.is_some(), Ordering::Relaxed);
        VIEWS.with(|views| {
            for controller in views.borrow().iter() {
                // SAFETY: oggetti WebKit usati sul thread principale.
                unsafe {
                    controller.removeAllContentRuleLists();
                    if let Some(filter) = &filter {
                        controller.addContentRuleList(filter);
                    }
                }
            }
        });
        FILTER.with(|slot| *slot.borrow_mut() = filter);
    }

    pub fn set_rules(cache: &Path, rules: Option<String>) {
        let Some(rules) = rules else {
            install(None);
            return;
        };
        let Some(main) = MainThreadMarker::new() else {
            eprintln!("Aegis: blocco non attivato, thread sbagliato");
            return;
        };
        if std::fs::create_dir_all(cache).is_err() {
            eprintln!("Aegis: blocco non attivato, cartella non scrivibile");
            return;
        }
        let size = rules.len();
        let digest = compiled::digest(&rules);
        let same = compiled::same(cache, &digest);
        // SAFETY: chiamata sul thread principale; il blocco vive finché serve a WebKit.
        unsafe {
            // Un archivio esplicito: quello predefinito dipende dal pacchetto `.app`.
            let folder = NSURL::fileURLWithPath(&NSString::from_str(&cache.to_string_lossy()));
            let Some(store) = WKContentRuleListStore::storeWithURL(Some(&folder), main) else {
                eprintln!("Aegis: blocco non attivato, archivio delle regole assente");
                return;
            };
            let folder_path = cache.to_path_buf();
            let mark = digest.clone();
            let done = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
                match Retained::retain(list) {
                    Some(list) => {
                        compiled::remember(&folder_path, &mark);
                        install(Some(list));
                        eprintln!("Aegis: blocco attivo ({size} byte di regole)");
                    }
                    None => eprintln!(
                        "Aegis: regole di blocco rifiutate da WebKit: {}",
                        error
                            .as_ref()
                            .map(|e| e.localizedDescription().to_string())
                            .unwrap_or_default()
                    ),
                }
            });
            let compile = {
                let store = store.clone();
                let cache = cache.to_path_buf();
                move || {
                    compiled::forget(&cache);
                    store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                        Some(&NSString::from_str("aegis")),
                        Some(&NSString::from_str(&rules)),
                        Some(&done),
                    );
                }
            };
            if same {
                // Già compilate: si caricano senza rifare il lavoro.
                let fallback = std::cell::Cell::new(Some(compile));
                let found = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
                    match Retained::retain(list) {
                        Some(list) => {
                            eprintln!("Aegis: blocco attivo (regole già compilate)");
                            install(Some(list));
                        }
                        None => {
                            if let Some(compile) = fallback.take() {
                                compile();
                            }
                        }
                    }
                });
                store.lookUpContentRuleListForIdentifier_completionHandler(
                    Some(&NSString::from_str("aegis")),
                    Some(&found),
                );
            } else {
                compile();
            }
        }
    }
}

/// Su Windows questo programma serve solo per provare il guscio comune.
#[cfg(windows)]
mod system {
    use super::*;
    use std::path::Path;

    pub fn prepare(_window: &Window) {}
    pub fn attach(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
        builder.build_as_child(window)
    }
    pub fn remember_shell(_view: &WebView) {}

    /// WebKit usa il resolver del sistema: una risoluzione anticipata ne riempie la cache.
    pub fn prefetch_dns(_view: Option<&WebView>, host: &str) {
        crate::address::resolve_later(host);
    }
    pub fn panel_builder(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
        builder
    }
    pub fn filter_view(_view: &WebView) {}
    pub fn set_rules(_cache: &Path, _rules: Option<String>) {}
    pub fn cancel_download(_path: &Path) -> bool {
        false
    }
    pub fn clear_sites(_view: &WebView, _covers: impl Fn(&str) -> bool + 'static) {}

    pub fn snapshot(_view: &WebView, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        done(None)
    }
    pub fn capture_page(_view: &WebView, _max: u32, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        done(None)
    }
}

pub use system::*;
