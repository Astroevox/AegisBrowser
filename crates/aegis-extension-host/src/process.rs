//! Processi del motore terminati in modo anomalo.
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{Interface, PWSTR, Result};
use wry::{WebView, WebViewExtWindows};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessFailure {
    pub process: &'static str,
    pub reason: &'static str,
    pub exit_code: i32,
    /// Nome dato dal motore ai processi di servizio. Vuoto per le pagine.
    pub detail: String,
}

/// `None` per le pagine che non rispondono: sono ancora vive e possono riprendersi.
fn process(kind: COREWEBVIEW2_PROCESS_FAILED_KIND) -> Option<&'static str> {
    Some(match kind {
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => return None,
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => "browser",
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => "pagina",
        COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED => "cornice",
        COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED => "grafica",
        COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED => "servizio",
        _ => "altro",
    })
}

fn reason(value: COREWEBVIEW2_PROCESS_FAILED_REASON) -> &'static str {
    match value {
        COREWEBVIEW2_PROCESS_FAILED_REASON_UNRESPONSIVE => "non risponde",
        COREWEBVIEW2_PROCESS_FAILED_REASON_TERMINATED => "terminato dall’esterno",
        COREWEBVIEW2_PROCESS_FAILED_REASON_CRASHED => "arresto anomalo",
        COREWEBVIEW2_PROCESS_FAILED_REASON_LAUNCH_FAILED => "avvio non riuscito",
        COREWEBVIEW2_PROCESS_FAILED_REASON_OUT_OF_MEMORY => "memoria esaurita",
        COREWEBVIEW2_PROCESS_FAILED_REASON_PROFILE_DELETED => "profilo eliminato",
        _ => "imprevisto",
    }
}

/// Chiama `report` quando un processo di questa vista termina da solo.
pub fn on_process_failed(view: &WebView, report: impl Fn(ProcessFailure) + 'static) -> Result<()> {
    let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        let mut why = COREWEBVIEW2_PROCESS_FAILED_REASON::default();
        let mut exit_code = 0;
        let mut detail = String::new();
        // SAFETY: l'argomento vale per questa chiamata; le uscite sono locali.
        unsafe {
            args.ProcessFailedKind(&mut kind)?;
            if let Ok(more) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                let _ = more.Reason(&mut why);
                let _ = more.ExitCode(&mut exit_code);
                let mut text = PWSTR::null();
                if more.ProcessDescription(&mut text).is_ok() {
                    detail = take_pwstr(text);
                }
            }
        }
        if let Some(process) = process(kind) {
            report(ProcessFailure {
                process,
                reason: reason(why),
                exit_code,
                detail,
            });
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: il controllo possiede il gestore sul proprio thread.
    unsafe { view.webview().add_ProcessFailed(&handler, &mut token) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hung_pages_are_not_crashes() {
        assert_eq!(
            process(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE),
            None
        );
        assert_eq!(
            process(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED),
            Some("pagina")
        );
        assert_eq!(
            reason(COREWEBVIEW2_PROCESS_FAILED_REASON_CRASHED),
            "arresto anomalo"
        );
    }
}
