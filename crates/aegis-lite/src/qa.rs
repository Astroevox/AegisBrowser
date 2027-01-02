//! Diagnostica per la CI, solo con la feature `qa`: esegue lo script indicato in
//! `AEGIS_QA_SCRIPT` nella barra e stampa ciò che la barra riferisce.
use crate::App;
use tao::event_loop::ControlFlow;

/// Parte quando la barra si dichiara pronta: un invio a tempo può andare perso
/// se la macchina è lenta a caricarla.
#[cfg(feature = "qa")]
fn start(app: &App) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    let Some(script) =
        std::env::var_os("AEGIS_QA_SCRIPT").and_then(|path| std::fs::read_to_string(path).ok())
    else {
        return;
    };
    let reply = app.proxy.clone();
    STARTED.call_once(move || {
        std::thread::spawn(move || {
            println!("QA: barra pronta");
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = reply.send_event(crate::Msg::Script(script));
            std::thread::sleep(std::time::Duration::from_secs(360));
            eprintln!("QA: tempo scaduto");
            std::process::exit(2);
        });
    });
}

#[cfg(feature = "qa")]
pub fn command(app: &mut App, name: &str, id: u64, value: &str, flow: &mut ControlFlow) -> bool {
    match name {
        // Resta da gestire anche al programma.
        "ready" => {
            start(app);
            return false;
        }
        "qaLog" => println!("QA {value}"),
        "qaProbe" => {
            if let Some(view) = app.views.get(&id) {
                let reply = app.proxy.clone();
                let _ = view.evaluate_script_with_callback(value, move |result| {
                    let _ = reply.send_event(crate::Msg::Script(format!(
                        "window.qaAnswer({})",
                        serde_json::json!(result)
                    )));
                });
            }
        }
        // Ridimensiona la finestra come farebbe il gestore delle finestre.
        "qaResize" => {
            if let Some((w, h)) = value.split_once(',')
                && let (Ok(w), Ok(h)) = (w.parse::<f64>(), h.parse::<f64>())
            {
                app.win.set_inner_size(tao::dpi::LogicalSize::new(
                    w.clamp(640., 4000.),
                    h.clamp(460., 3000.),
                ));
            }
        }
        "qaRelayout" => crate::platform::relayout(),
        "qaSpare" => app.script(&format!("window.qaAnswer({})", app.spare.is_some())),
        "qaRules" => app.script(&format!("window.qaAnswer({})", crate::platform::blocking())),
        "qaQuit" => *flow = ControlFlow::Exit,
        _ => return false,
    }
    true
}

#[cfg(not(feature = "qa"))]
pub fn command(_: &mut App, _: &str, _: u64, _: &str, _: &mut ControlFlow) -> bool {
    false
}

/// Chiesto dal menu sopra le pagine solo durante i suoi controlli, qui mai attivi.
pub fn finish(_report: &str) {}
