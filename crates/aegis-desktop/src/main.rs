#![windows_subsystem = "windows"]
#![forbid(unsafe_code)]
mod addons;
mod address;
use aegis_extension_host as runtime;
mod app;
mod bitwarden;
mod blocker;
mod bookmarks;
mod commands;
mod crash;
mod crx;
mod doh;
mod downloads;
mod drm;
mod engine;
mod extensions;
mod features;
mod files;
mod imports;
mod instance;
mod layout;
mod lists;
mod native_panel;
mod package;
mod page;
mod parallel;
mod passwords;
mod popup;
mod profiles;
#[cfg_attr(not(feature = "qa"), path = "qa_off.rs")]
mod qa;
mod reader;
mod session_mode;
mod shell_page;
mod shell_profile;
mod shot;
mod store;
mod studio;
mod sync;
mod translation;
mod update;
mod utilities;

pub(crate) use address::{allowed, external, shell_origin};
use app::App;
use session_mode::Mode;
use std::time::Duration;
use tao::{
    dpi::LogicalSize,
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
    window::{Window, WindowBuilder},
};

pub(crate) enum Msg {
    Preferences(String),
    Fullscreen(u64, bool),
    Key(u64, runtime::Key),
    External(String),
    Command(String),
    SuspendReady(u64, u8),
    Paused(u64, bool),
    Addons(Box<addons::Event>),
    Preview(u64, serde_json::Value),
    PageUpdate(u64, String),
    Loaded(u64),
    #[cfg_attr(not(feature = "qa"), allow(dead_code))]
    StyleCheck(u64, Option<u16>),
    OpenTab(u64, String),
    RequestContext(u64),
    /// Link lasciato sul bordo della finestra: va aperto in una finestra nuova.
    DragOut(u64, String),
    /// Larghezza in px CSS che chiede la pagina del pannello laterale.
    SideFit(f64),
    StoreChanged(u64),
    /// Filtri estetici: la scheda li chiede, con le classi e gli id che contiene.
    Cosmetic(u64, Option<String>),
    /// La pagina chiede contenuti protetti che il motore non riproduce.
    Drm(u64, String),
    StoreOffer(u64, String),
    ClosePopup(u64, u64),
    ContextPoint(u64, u16, u16),
    Segments(u64, u64, Vec<String>),
    Panel(u64, i32),
    PanelReady(u64),
    Memo(u64, String),
    Popup(Box<popup::Request>),
    PopupChanged(tao::window::WindowId),
    PopupClose(tao::window::WindowId),
    Download(runtime::Download),
    /// Download in attesa: si prova a dividerlo in più connessioni.
    DownloadOffer(runtime::Starting),
    DownloadProbed(runtime::Starting, Option<Box<parallel::Plan>>),
    Permissions(Option<Vec<runtime::Permission>>),
    Passwords(passwords::Event),
    Update(update::Event),
    /// Risposta pronta per la barra, composta solo da codice e JSON.
    Studio(String),
}

/// Popup con dimensioni (accessi, pagamenti) o vuoti: serve la finestra vera,
/// altrimenti la pagina perde `window.opener`.
pub(crate) fn real_popup(url: &str, sized: bool) -> bool {
    (url.is_empty() || url == "about:blank") || (sized && allowed(url))
}
fn main() {
    if let Err(error) = run() {
        // Senza console un errore di avvio sarebbe invisibile.
        if !std::env::args().any(|a| a.starts_with("--check-")) {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("AegisBrowser")
                .set_description(format!("Impossibile avviare AegisBrowser.\n\n{error}"))
                .show();
        }
        std::process::exit(1);
    }
}

fn window(
    events: &EventLoop<Msg>,
    visible: bool,
    title: &str,
) -> Result<Window, tao::error::OsError> {
    use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
    let icon = tao::window::Icon::from_resource(1, None).ok();
    WindowBuilder::new()
        .with_window_icon(icon.clone())
        .with_taskbar_icon(icon)
        .with_visible(visible)
        .with_decorations(false)
        .with_title(title)
        .with_inner_size(LogicalSize::new(1240., 820.))
        .with_min_inner_size(LogicalSize::new(640., 460.))
        .build(events)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = Mode::from_args(&args);
    let root = std::path::PathBuf::from(std::env::var("LOCALAPPDATA")?).join("AegisBrowser");
    let id = profiles::from_args(&args)?;
    if !args.iter().any(|a| a.starts_with("--check-")) {
        crash::install(&root, &id, mode == Mode::Private);
    }
    let events = EventLoopBuilder::<Msg>::with_user_event().build();
    let qa = qa::Qa::new();
    if wry::webview_version().is_err() {
        return Err("Manca Microsoft Edge WebView2 Runtime. Installalo da https://developer.microsoft.com/microsoft-edge/webview2/ e riapri AegisBrowser.".into());
    }
    if !qa.active && profiles::find(&root, &id).is_none() {
        return Err(format!("Il profilo «{id}» non esiste più.").into());
    }
    let start_url = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .and_then(|a| external(a));
    let base = profiles::base(&root, &id);
    std::fs::create_dir_all(&base)?;
    if !qa.active && mode == Mode::Primary {
        let claimed = instance::claim(&base, start_url.as_deref())
            .map_err(|e| format!("AegisBrowser è già aperto ma non risponde. {e}"))?;
        let Some(primary) = claimed else {
            return Ok(());
        };
        let proxy = events.create_proxy();
        primary.listen(move |url| {
            let _ = proxy.send_event(Msg::External(url));
        });
        let data = root.clone();
        std::thread::spawn(move || {
            session_mode::clean_private(&data);
            profiles::sweep(&data);
        });
    }
    // Il file di blocco della finestra privata resta aperto fino alla chiusura.
    let mut private_lock = None;
    let dir = match (qa.profile_dir(), mode) {
        (Some(dir), _) => dir,
        (None, Mode::Private) => {
            let (dir, lock) = session_mode::private_profile(&root)?;
            private_lock = Some(lock);
            dir
        }
        (None, _) => base.join("WebProfile"),
    };
    let place = features::Place {
        root: if qa.active { dir.clone() } else { root },
        id,
    };
    let win = window(&events, !qa.active, &features::title(&place, mode))?;
    qa.prepare(&dir)?;
    let mut app = App::new(&events, win, dir, qa, start_url, mode, place)?;
    let deadline: Option<std::time::Instant> = app
        .qa
        .timeout(app.manager.probe_requested())
        .map(|seconds| std::time::Instant::now() + Duration::from_secs(seconds));
    events.run(move |event, target, flow| {
        let _ = &private_lock;
        *flow = match deadline {
            Some(deadline) => {
                app.qa.check_deadline(deadline);
                ControlFlow::WaitUntil(deadline)
            }
            None => ControlFlow::Wait,
        };
        app.handle(event, target, flow);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_accepts_web_addresses_only() {
        for value in [
            "https://example.org:8443/?x=1#info",
            "https://[::1]:8443/",
            "https://example.org/a%20b",
        ] {
            assert!(allowed(value), "{value}");
        }
        for value in [
            "http://example.org",
            "file:///test",
            "https:///empty",
            "https://user@example.org/",
            "https://example.org:65536/",
            "https://example.org/a b",
        ] {
            assert!(!allowed(value), "{value}");
        }
    }

    #[test]
    fn external_addresses_are_upgraded() {
        assert_eq!(
            external("HTTP://example.org/a").as_deref(),
            Some("https://example.org/a")
        );
        assert_eq!(
            external("https://example.org/").as_deref(),
            Some("https://example.org/")
        );
        assert!(external("file:///c:/test").is_none());
        assert!(external("èèèè").is_none());
    }

    #[test]
    fn popups_keep_their_opener() {
        assert!(real_popup("about:blank", false));
        assert!(real_popup("https://example.org/login", true));
        assert!(!real_popup("https://example.org/", false));
        assert!(!real_popup("file:///test", true));
    }
}
