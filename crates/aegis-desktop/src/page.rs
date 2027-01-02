//! Costruzione delle viste: barra locale e pagine web.
use crate::{Msg, allowed, blocker::Blocker, crash, engine, passwords, popup, runtime, store};
use std::time::{Duration, Instant};
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{NewWindowResponse, WebContext, WebView};

pub use crate::layout::*;
pub use crate::shell_page::shell;

/// Blocco delle richieste e registro dei download, per schede e popup.
pub fn protect(view: &WebView, proxy: &EventLoopProxy<Msg>, blocker: &Blocker) {
    let rules = blocker.clone();
    let _ = runtime::filter_requests(view, move |request, page, kind| {
        rules.blocks(request, page, kind)
    });
    let scripts = blocker.clone();
    let _ = runtime::script_policy(view, move |url| scripts.script_allowed(url));
    let _ = view.set_document_script(&blocker.document_script());
    let _ = runtime::on_process_failed(view, |failure| crash::engine(&failure));
    let report = proxy.clone();
    let offer = proxy.clone();
    let _ = runtime::on_download(
        view,
        move |download| {
            let _ = report.send_event(Msg::Download(download));
        },
        move |starting| {
            let _ = offer.send_event(Msg::DownloadOffer(starting));
        },
    );
}

/// Spegne o riaccende l'audio della pagina, anche per i video che arrivano dopo.
pub fn mute_script(on: bool) -> String {
    format!("{}({on})", include_str!("site_mute.js"))
}

pub fn new_page(
    ctx: &mut WebContext,
    win: &Window,
    id: u64,
    url: &str,
    proxy: EventLoopProxy<Msg>,
    blocker: &Blocker,
) -> wry::Result<WebView> {
    let p = proxy.clone();
    let q = proxy.clone();
    let menu_proxy = proxy.clone();
    let last_context = std::cell::Cell::new(None::<Instant>);
    let gate = passwords::Gate::default();
    let last_offer = std::cell::Cell::new(None::<Instant>);
    let quota = std::cell::Cell::new((Instant::now(), 0u32));
    let fullscreen = proxy.clone();
    let counter = blocker.clone();
    let handlers = proxy.clone();
    let keys = proxy.clone();
    let view = engine::builder(ctx)
        .with_bounds(page_rect(win, &Layout::default(), Slot::Whole))
        .with_navigation_handler(|s| allowed(&s))
        .with_initialization_script(include_str!("page_context.js"))
        .with_initialization_script(include_str!("cosmetic.js"))
        .with_initialization_script(include_str!("drm.js"))
        .with_initialization_script(include_str!("drag_out.js"))
        .with_initialization_script(include_str!("side_fit.js"))
        .with_initialization_script(passwords::page_script())
        .with_ipc_handler(move |req| {
            if let Some(token) = req
                .body()
                .strip_prefix("closePopup:")
                .and_then(|s| s.parse::<u64>().ok())
            {
                let _ = menu_proxy.send_event(Msg::ClosePopup(id, token));
                return;
            }
            if let Some(need) = req.body().strip_prefix("sideFit:") {
                if id == crate::studio::SIDE
                    && let Ok(need) = need.parse::<f64>()
                {
                    let _ = menu_proxy.send_event(Msg::SideFit(need));
                }
                return;
            }
            if let Some(url) = req.body().strip_prefix("dragOut:") {
                if allowed(url) {
                    let _ = menu_proxy.send_event(Msg::DragOut(id, url.to_owned()));
                }
                return;
            }
            if let Some(system) = req.body().strip_prefix("drm:") {
                let _ = menu_proxy.send_event(Msg::Drm(id, system.chars().take(60).collect()));
                return;
            }
            if let Some(names) = req.body().strip_prefix("cosmetic") {
                // Al massimo 40 richieste al secondo: il resto si ignora.
                let (start, count) = quota.get();
                let (start, count) = if start.elapsed() > Duration::from_secs(1) {
                    (Instant::now(), 0)
                } else {
                    (start, count)
                };
                quota.set((start, count + 1));
                if count < 40 {
                    let names = names.strip_prefix(':').map(str::to_owned);
                    let _ = menu_proxy.send_event(Msg::Cosmetic(id, names));
                }
                return;
            }
            if let Some(event) = passwords::message(id, &gate, req.body(), &req.uri().to_string()) {
                let _ = menu_proxy.send_event(Msg::Passwords(event));
                return;
            }
            if req.body() == "storeOffer" {
                if let Some(ext) = store::detail(&req.uri().to_string())
                    && last_offer
                        .get()
                        .is_none_or(|t| t.elapsed() > Duration::from_millis(650))
                {
                    last_offer.set(Some(Instant::now()));
                    let _ = menu_proxy.send_event(Msg::StoreOffer(id, ext));
                }
                return;
            }
            if req.body() == "storeChanged" && req.uri().host() == Some("chromewebstore.google.com")
            {
                let _ = menu_proxy.send_event(Msg::StoreChanged(id));
                return;
            }
            if req.body() == "context"
                && allowed(&req.uri().to_string())
                && last_context
                    .get()
                    .is_none_or(|t| t.elapsed() > Duration::from_millis(150))
            {
                last_context.set(Some(Instant::now()));
                let _ = menu_proxy.send_event(Msg::RequestContext(id));
            }
        })
        .with_document_title_changed_handler(move |title| {
            let title: String = title.chars().take(512).collect();
            let _ = p.send_event(Msg::PageUpdate(
                id,
                format!("update({id},'title',{})", serde_json::json!(title)),
            ));
        })
        .with_on_page_load_handler(move |event, url| {
            if !allowed(&url) {
                return;
            }
            if matches!(event, wry::PageLoadEvent::Started) {
                counter.reset_page(&url);
            }
            let mut script = format!("update({id},'url',{});", serde_json::json!(url));
            if matches!(event, wry::PageLoadEvent::Finished) {
                let _ = q.send_event(Msg::Loaded(id));
                script.push_str(&format!("update({id},'visited',true);"))
            }
            let _ = q.send_event(Msg::PageUpdate(id, script));
        })
        .with_new_window_req_handler(move |url, features| {
            if let Some(response) = popup::answer(&url, features, &proxy) {
                return response;
            }
            if allowed(&url) {
                let _ = proxy.send_event(Msg::OpenTab(id, url));
            }
            NewWindowResponse::Deny
        })
        .build_as_child(win)?;
    // I filtri vanno attivati prima di caricare il sito.
    protect(&view, &handlers, blocker);
    view.load_url(url)?;
    let icon = handlers.clone();
    let _ = runtime::on_favicon(&view, move |png| {
        // Le icone vere stanno sotto i 64 KB; oltre è un'immagine qualsiasi.
        let data = (png.starts_with(b"\x89PNG") && png.len() <= 64 * 1024).then(|| {
            use base64::Engine;
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&png)
            )
        });
        let _ = icon.send_event(Msg::PageUpdate(
            id,
            format!("siteFavicon({id},{})", serde_json::json!(data)),
        ));
    });
    let _ = runtime::on_fullscreen(&view, move |active| {
        let _ = fullscreen.send_event(Msg::Fullscreen(id, active));
    });
    let _ = runtime::accelerator_keys(&view, true, move |key| {
        let _ = keys.send_event(Msg::Key(id, key));
    });
    Ok(view)
}

/// Vero se il puntatore è sul bordo della finestra o fuori da essa. Il margine
/// copre anche i bordi invisibili di Windows quando la finestra è ingrandita.
pub fn pointer_at_edge(win: &Window) -> bool {
    let (Ok(cursor), Ok(origin)) = (win.cursor_position(), win.outer_position()) else {
        return false;
    };
    let size = win.outer_size();
    at_edge(
        (cursor.x, cursor.y),
        (origin.x.into(), origin.y.into()),
        (size.width.into(), size.height.into()),
        20.0 * win.scale_factor(),
    )
}

fn at_edge(cursor: (f64, f64), origin: (f64, f64), size: (f64, f64), margin: f64) -> bool {
    let (x, y) = (cursor.0 - origin.0, cursor.1 - origin.1);
    x < margin || y < margin || x > size.0 - margin || y > size.1 - margin
}

#[cfg(test)]
mod edge_tests {
    use super::at_edge;

    #[test]
    fn solo_bordo_o_fuori() {
        let (o, s, m) = ((100.0, 100.0), (800.0, 600.0), 20.0);
        assert!(!at_edge((500.0, 400.0), o, s, m));
        assert!(at_edge((105.0, 400.0), o, s, m));
        assert!(at_edge((50.0, 400.0), o, s, m));
        assert!(at_edge((890.0, 400.0), o, s, m));
        assert!(at_edge((500.0, 1000.0), o, s, m));
        assert!(!at_edge((121.0, 121.0), o, s, m));
    }
}
