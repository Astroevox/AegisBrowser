use objc2::DeclaredClass;
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_web_kit::{
  WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationResponse,
  WKNavigationResponsePolicy,
};

#[cfg(target_os = "ios")]
use crate::wkwebview::ios::WKWebView::WKWebView;
#[cfg(target_os = "macos")]
use objc2_web_kit::WKWebView;

use crate::PageLoadEvent;

use super::class::wry_navigation_delegate::WryNavigationDelegate;

pub(crate) fn did_commit_navigation(
  this: &WryNavigationDelegate,
  webview: &WKWebView,
  _navigation: &WKNavigation,
) {
  unsafe {
    // Call on_load_handler
    if let Some(on_page_load) = &this.ivars().on_page_load_handler {
      on_page_load(PageLoadEvent::Started);
    }

    // Inject scripts
    let mut pending_scripts = this.ivars().pending_scripts.lock().unwrap();
    if let Some(scripts) = &*pending_scripts {
      for script in scripts {
        webview.evaluateJavaScript_completionHandler(&NSString::from_str(script), None);
      }
      *pending_scripts = None;
    }
  }
}

pub(crate) fn did_finish_navigation(
  this: &WryNavigationDelegate,
  _webview: &WKWebView,
  _navigation: &WKNavigation,
) {
  if let Some(on_page_load) = &this.ivars().on_page_load_handler {
    on_page_load(PageLoadEvent::Finished);
  }
}

// Aegis: JavaScript acceso o spento per sito, scelto a ogni navigazione principale.
thread_local! {
  static SCRIPT_POLICY: std::cell::RefCell<Option<Box<dyn Fn(&str) -> bool>>> =
    const { std::cell::RefCell::new(None) };
}

/// `allowed(indirizzo)` decide se la pagina principale può eseguire JavaScript.
/// Gli script della vista (`evaluate_script`) restano sempre permessi.
pub fn set_script_policy(allowed: impl Fn(&str) -> bool + 'static) {
  SCRIPT_POLICY.with(|slot| *slot.borrow_mut() = Some(Box::new(allowed)));
}

// Navigation handler con le preferenze della pagina (macOS 10.15+).
pub(crate) fn navigation_policy_preferences(
  this: &WryNavigationDelegate,
  webview: &WKWebView,
  action: &WKNavigationAction,
  preferences: &objc2_web_kit::WKWebpagePreferences,
  handler: &block2::Block<
    dyn Fn(WKNavigationActionPolicy, std::ptr::NonNull<objc2_web_kit::WKWebpagePreferences>),
  >,
) {
  let policy = std::rc::Rc::new(std::cell::Cell::new(WKNavigationActionPolicy::Cancel));
  let chosen = policy.clone();
  let decide = block2::RcBlock::new(move |p: WKNavigationActionPolicy| chosen.set(p));
  navigation_policy(this, webview, action, &decide);
  unsafe {
    let main = action.targetFrame().is_some_and(|frame| frame.isMainFrame());
    if main && policy.get() == WKNavigationActionPolicy::Allow {
      if let Some(url) = action.request().URL().and_then(|u| u.absoluteString()) {
        let allowed = SCRIPT_POLICY.with(|slot| {
          slot
            .borrow()
            .as_ref()
            .map_or(true, |policy| policy(&url.to_string()))
        });
        preferences.setAllowsContentJavaScript(allowed);
      }
    }
  }
  (*handler).call((policy.get(), std::ptr::NonNull::from(preferences)));
}

// Navigation handler
pub(crate) fn navigation_policy(
  this: &WryNavigationDelegate,
  _webview: &WKWebView,
  action: &WKNavigationAction,
  handler: &block2::Block<dyn Fn(WKNavigationActionPolicy)>,
) {
  unsafe {
    // shouldPerformDownload is only available on macOS 11.3+
    let can_download = action.respondsToSelector(objc2::sel!(shouldPerformDownload));
    let should_download: bool = if can_download {
      action.shouldPerformDownload()
    } else {
      false
    };
    let request = action.request();
    let url = request.URL().unwrap().absoluteString().unwrap();

    if should_download {
      let has_download_handler = this.ivars().has_download_handler;
      if has_download_handler {
        (*handler).call((WKNavigationActionPolicy::Download,));
      } else {
        (*handler).call((WKNavigationActionPolicy::Cancel,));
      }
    } else {
      let function = &this.ivars().navigation_policy_function;
      match function(url.to_string()) {
        true => (*handler).call((WKNavigationActionPolicy::Allow,)),
        false => (*handler).call((WKNavigationActionPolicy::Cancel,)),
      };
    }
  }
}

// Navigation handler
pub(crate) fn navigation_policy_response(
  this: &WryNavigationDelegate,
  _webview: &WKWebView,
  response: &WKNavigationResponse,
  handler: &block2::Block<dyn Fn(WKNavigationResponsePolicy)>,
) {
  unsafe {
    let can_show_mime_type = response.canShowMIMEType();

    if !can_show_mime_type {
      let has_download_handler = this.ivars().has_download_handler;
      if has_download_handler {
        (*handler).call((WKNavigationResponsePolicy::Download,));
        return;
      }
    }

    (*handler).call((WKNavigationResponsePolicy::Allow,));
  }
}

pub(crate) fn web_content_process_did_terminate(
  this: &WryNavigationDelegate,
  _webview: &WKWebView,
) {
  if let Some(on_web_content_process_terminate) =
    &this.ivars().on_web_content_process_terminate_handler
  {
    on_web_content_process_terminate();
  }
}
