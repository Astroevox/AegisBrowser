//! Il documento della barra, comune a tutti i sistemi.
use crate::reader;

pub const CSP: &str = "default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval' blob:; worker-src blob:; connect-src 'self' blob:; style-src 'unsafe-inline'; img-src data: blob:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";

pub fn shell(mode: &str) -> String {
    include_str!("shell.html")
        .replace(
            "__STYLE__",
            concat!(
                include_str!("browser.css"),
                include_str!("panel.css"),
                include_str!("studio.css"),
                include_str!("passwords.css"),
                include_str!("features.css")
            ),
        )
        // La versione mostrata nelle impostazioni segue quella del pacchetto.
        .replace("__AEGIS_VERSION__", env!("CARGO_PKG_VERSION"))
        .replace("__ICONS__", include_str!("icons.js"))
        .replace("__PANEL__", include_str!("panel.js"))
        .replace("__SCENE__", include_str!("scene.js"))
        .replace(
            "__LIBRARY__",
            &include_str!("library.js").replace("__MODE__", mode),
        )
        .replace("__TABS__", include_str!("tabs.js"))
        .replace("__MENU__", include_str!("menu.js"))
        .replace("__PICKER__", include_str!("picker.js"))
        .replace("__OMNIBOX__", include_str!("omnibox.js"))
        .replace("__SESSION__", include_str!("session.js"))
        .replace("__TRANSFER__", include_str!("transfer.js"))
        .replace("__ADDONS__", include_str!("addons.js"))
        .replace("__ACTIONS__", include_str!("actions.js"))
        .replace("__EXTRAS__", include_str!("extras.js"))
        .replace("__FEATURES__", include_str!("features.js"))
        .replace("__STUDIO__", include_str!("studio.js"))
        .replace("__PRODUCTIVITY__", include_str!("productivity.js"))
        .replace(
            "__PASSWORDS__",
            concat!(
                include_str!("passwords_panel.js"),
                include_str!("passwords.js")
            ),
        )
        .replace("__READER_STYLE__", &reader::engine(true))
        .replace("__READER__", include_str!("reader.js"))
        .replace("__ENGINE__", include_str!("local_engine.js"))
        .replace("__TOOLS__", include_str!("tools.js"))
        .replace("__APP__", include_str!("app.js"))
}
