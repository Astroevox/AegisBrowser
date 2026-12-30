//! Download dalla barra: prova a più connessioni, altrimenti il motore.
use crate::{Msg, app::App, parallel, runtime};
use std::sync::{Arc, atomic::Ordering};

impl App {
    /// Download appena chiesto: si prova il server in un altro thread.
    pub fn download_offer(&mut self, starting: runtime::Starting) {
        let wanted = parallel::load(&self.place.settings());
        if wanted < 2 {
            runtime::resolve_download(starting.key, false);
            return;
        }
        self.jobs.insert(starting.key, Arc::default());
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let request = request(&starting);
            let plan = parallel::client()
                .ok()
                .and_then(|client| parallel::probe(&client, &request, starting.total, wanted));
            let _ = proxy.send_event(Msg::DownloadProbed(starting, plan.map(Box::new)));
        });
    }

    pub fn download_probed(
        &mut self,
        starting: runtime::Starting,
        plan: Option<Box<parallel::Plan>>,
    ) {
        let key = starting.key;
        let Some(cancel) = self.jobs.get(&key).cloned() else {
            runtime::resolve_download(key, false);
            return;
        };
        // Annullato mentre si provava il server: il motore rinuncia e basta.
        if cancel.load(Ordering::Relaxed) {
            runtime::resolve_download(key, true);
            self.report(
                key,
                starting.path,
                0,
                starting.total,
                runtime::DownloadState::Cancelled,
                1,
            );
            return;
        }
        let (Some(plan), Some(path), Ok(client)) = (
            plan,
            parallel::destination(&starting.path),
            parallel::client(),
        ) else {
            self.jobs.remove(&key);
            runtime::resolve_download(key, false);
            return;
        };
        runtime::resolve_download(key, true);
        let proxy = self.proxy.clone();
        let request = request(&starting);
        std::thread::spawn(move || {
            parallel::run(client, *plan, request, path, cancel, |p| {
                let _ = proxy.send_event(Msg::Download(runtime::Download {
                    key,
                    path: p.path,
                    received: p.received as i64,
                    total: p.total as i64,
                    state: match p.state {
                        parallel::State::Running => runtime::DownloadState::Running,
                        parallel::State::Done => runtime::DownloadState::Done,
                        parallel::State::Failed => runtime::DownloadState::Failed,
                        parallel::State::Cancelled => runtime::DownloadState::Cancelled,
                    },
                    connections: p.connections,
                }));
            });
        });
    }

    fn report(
        &self,
        key: u64,
        path: std::path::PathBuf,
        received: i64,
        total: i64,
        state: runtime::DownloadState,
        connections: u32,
    ) {
        let _ = self.proxy.send_event(Msg::Download(runtime::Download {
            key,
            path,
            received,
            total,
            state,
            connections,
        }));
    }

    pub fn download_cancel(&mut self, key: u64) {
        match self.jobs.get(&key) {
            Some(cancel) => cancel.store(true, Ordering::Relaxed),
            None => runtime::cancel_download(key),
        }
    }

    pub fn download_status(&self, failed: bool) {
        self.script(&format!(
            "downloadConnections({},{failed})",
            parallel::load(&self.place.settings())
        ));
    }

    pub fn download_connections(&self, value: &str) {
        let saved = value
            .parse()
            .is_ok_and(|n| parallel::save(&self.place.settings(), n).is_ok());
        self.download_status(!saved);
    }
}

fn request(starting: &runtime::Starting) -> parallel::Request {
    parallel::Request {
        uri: starting.uri.clone(),
        cookie: starting.cookie.clone(),
        referer: starting.referer.clone(),
        agent: starting.agent.clone(),
    }
}
