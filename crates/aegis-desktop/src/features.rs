//! Comandi di DNS cifrato, rapporti di arresto e profili.
use crate::{
    app::App,
    crash, doh, engine,
    profiles::{self, Profile},
    session_mode::{self, Mode},
};
use serde_json::json;
use std::path::PathBuf;

/// Profilo della finestra. `root` è la cartella dati comune a tutti i profili.
#[derive(Clone)]
pub struct Place {
    pub root: PathBuf,
    pub id: String,
}

impl Place {
    /// Cartella delle preferenze: nelle finestre private è quella del profilo di origine.
    pub fn settings(&self) -> PathBuf {
        profiles::base(&self.root, &self.id).join("WebProfile")
    }
}

/// Il profilo compare nel titolo solo se ce n'è più di uno.
pub fn title(place: &Place, mode: Mode) -> String {
    let list = profiles::list(&place.root);
    let name = list
        .iter()
        .find(|p| p.id == place.id && list.len() > 1)
        .map(|p| format!(" — {}", p.name))
        .unwrap_or_default();
    let private = if mode == Mode::Private {
        " — Privata"
    } else {
        ""
    };
    format!("AegisBrowser{name}{private}")
}

impl App {
    /// Stato iniziale, inviato quando la barra è pronta.
    pub fn features_ready(&self) {
        self.dns_status(false);
        self.download_status(false);
        self.profile_list(None);
        // Una finestra privata non parla di ciò che è successo nelle altre.
        if self.session != Mode::Private && !self.qa.active {
            let dir = crash::dir(&self.place.root);
            let notice = crash::notice(&dir);
            self.script(&format!(
                "features.crash({},{})",
                crash::count(&dir),
                json!(notice)
            ));
        }
    }

    fn dns_status(&self, failed: bool) {
        self.script(&format!(
            "features.dns({})",
            engine::dns_status(&self.place.settings(), failed)
        ));
    }

    pub fn set_dns(&self, value: &str) {
        let saved = doh::Doh::parse(value)
            .is_some_and(|choice| doh::save(&self.place.settings(), &choice).is_ok());
        self.dns_status(!saved);
    }

    /// Risoluzione anticipata solo con il DNS in chiaro: con DoH Chromium non usa
    /// la cache di sistema, e una richiesta in chiaro scoprirebbe il nome.
    pub fn prefetch(&self, value: &str) {
        if let Some(host) = crate::address::prefetch_host(value)
            && matches!(doh::load(&self.place.settings()), doh::Doh::Off)
        {
            crate::address::resolve_later(host);
        }
    }

    pub fn crash_folder(&self) {
        let dir = crash::dir(&self.place.root);
        if !self.qa.active && std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::process::Command::new("explorer").arg(dir).spawn();
        }
    }

    pub fn profile_list(&self, error: Option<String>) {
        self.win.set_title(&title(&self.place, self.session));
        self.script(&format!(
            "features.profiles({})",
            json!({"current": self.place.id, "list": profiles::list(&self.place.root), "error": error})
        ));
    }

    /// `["", nome, colore]` crea un profilo, altrimenti il primo valore dice quale.
    pub fn profile_save(&self, value: &str) {
        let Ok((id, name, color)) = serde_json::from_str::<(String, String, String)>(value) else {
            return;
        };
        let done = if id.is_empty() {
            profiles::create(&self.place.root, &name, &color).map(drop)
        } else {
            profiles::update(&self.place.root, &id, &name, &color)
        };
        self.profile_list(done.err());
    }

    pub fn profile_delete(&self, id: &str) {
        let done = if id == self.place.id {
            Err("Apri un altro profilo per eliminare questo.".to_owned())
        } else {
            profiles::delete(&self.place.root, id)
        };
        self.profile_list(done.err());
    }

    /// Se il profilo è già aperto, la sua finestra principale torna in primo piano.
    pub fn profile_open(&self, id: &str) {
        let found: Option<Profile> = profiles::find(&self.place.root, id);
        let opened = found.is_some_and(|p| {
            self.qa.active || session_mode::spawn(Mode::Primary, None, &p.id).is_ok()
        });
        if !opened {
            self.profile_list(Some("Impossibile aprire questo profilo.".into()));
        }
    }
}
