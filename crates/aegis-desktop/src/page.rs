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
    let _ = runtime::on_fullscreen(&view, move |active| {
        let _ = fullscreen.send_event(Msg::Fullscreen(id, active));
    });
    let _ = runtime::accelerator_keys(&view, true, move |key| {
        let _ = keys.send_event(Msg::Key(id, key));
    });
    Ok(view)
}
