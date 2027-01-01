//! Blocco di pubblicità e tracciatori su Windows.
//!
//! Il motore `adblock` applica EasyList ed EasyPrivacy per intero: regole per
//! percorso e tipo di risorsa, eccezioni e filtri estetici. La lista interna,
//! solo per dominio e solo verso terze parti, vale anche senza liste scaricate.
//!
//! Il motore compilato sta in un file del profilo mappato in memoria: si apre in
//! pochi millisecondi e le sue pagine non sono RAM privata del processo.
use crate::{
    lists::{self, Choice, SitePrefs, site},
    runtime,
};
use adblock::{Engine, FilterSet, lists::ParseOptions, request::Request};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};
use url::Url;

// Limiti dei contatori, per non crescere senza fine.
const MAX_PAGES: usize = 512;
const MAX_DOMAINS: usize = 2048;
/// Limiti di un messaggio con i nomi presenti nella pagina.
const MAX_NAMES: usize = 2000;
const MAX_MESSAGE: usize = 256 * 1024;

#[derive(Default)]
struct Settings {
    choice: Choice,
    /// JavaScript e immagini spenti per sito, anche con il blocco spento.
    sites: SitePrefs,
    blocked: u64,
    /// Host della pagina -> (richieste bloccate, momento dell'ultimo blocco).
    pages: HashMap<String, (u64, u64)>,
    domains: HashMap<String, u64>,
}

impl Settings {
    fn record(&mut self, page: &str, domain: &str) {
        self.blocked += 1;
        let now = self.blocked;
        if !page.is_empty() {
            if let Some(entry) = self.pages.get_mut(page) {
                *entry = (entry.0 + 1, now);
            } else {
                // Esce la pagina ferma da più tempo.
                if self.pages.len() >= MAX_PAGES
                    && let Some(old) = self
                        .pages
                        .iter()
                        .min_by_key(|(_, entry)| entry.1)
                        .map(|(host, _)| host.clone())
                {
                    self.pages.remove(&old);
                }
                self.pages.insert(page.to_owned(), (1, now));
            }
        }
        if let Some(count) = self.domains.get_mut(domain) {
            *count += 1;
        } else {
            // Si scarta in blocco la metà meno frequente: succede di rado.
            if self.domains.len() >= MAX_DOMAINS {
                let mut all: Vec<_> = self.domains.drain().collect();
                all.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.1));
                all.truncate(MAX_DOMAINS / 2);
                self.domains.extend(all);
            }
            self.domains.insert(domain.to_owned(), 1);
        }
    }
}

/// Selettori da nascondere in una pagina.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cosmetic {
    pub host: String,
    pub selectors: Vec<String>,
    /// Vero se la pagina può chiedere anche le regole per classe e id.
    pub generic: bool,
}

#[derive(Clone)]
pub struct Blocker {
    domains: Arc<HashSet<String>>,
    /// Liste estese, sostituite per intero dopo un aggiornamento.
    engine: Arc<RwLock<Option<Engine>>>,
    settings: Arc<Mutex<Settings>>,
    profile: Arc<PathBuf>,
    /// Cambia a ogni avvio: l'impronta protetta non resta uguale tra le sessioni.
    seed: u32,
}

/// Vero se l'insieme contiene il nome o un suo dominio superiore.
fn suffix(mut name: &str, found: impl Fn(&str) -> bool) -> bool {
    loop {
        if found(name) {
            return true;
        }
        match name.split_once('.') {
            Some((_, rest)) => name = rest,
            None => return false,
        }
    }
}

fn host(url: &str) -> Option<String> {
    // Gli indirizzi `data:` possono pesare megabyte: non hanno un host.
    if url.starts_with("data:") {
        return None;
    }
    Url::parse(url)
        .ok()?
        .host_str()
        // "dominio.com." è lo stesso host di "dominio.com".
        .map(|h| h.trim_end_matches('.').to_owned())
        .filter(|h| !h.is_empty())
}

/// File del motore per le liste attuali: il nome cambia con liste e versione,
/// così una finestra ancora aperta continua a usare il proprio.
fn cache(profile: &Path) -> Option<PathBuf> {
    let folder = lists::folder(profile);
    let mut hasher = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut hasher);
    lists::cookies_on(profile).hash(&mut hasher);
    let mut any = false;
    for (name, _) in lists::sources(profile) {
        let meta = std::fs::metadata(folder.join(name)).ok();
        any |= meta.is_some();
        meta.map(|m| (m.len(), m.modified().ok())).hash(&mut hasher);
    }
    any.then(|| folder.join(format!("engine-{:016x}.dat", hasher.finish())))
}

fn compile(profile: &Path) -> Engine {
    let mut set = FilterSet::new(false);
    for text in lists::texts(profile) {
        set.add_filter_list(text, ParseOptions::default());
    }
    Engine::new_with_filter_set(set)
}

/// Toglie i motori superati; quelli usati da altre finestre non si cancellano.
fn sweep(current: &Path) {
    let Some(folder) = current.parent() else {
        return;
    };
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("engine-") && name.ends_with(".dat") && entry.path() != current {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl Blocker {
    /// Apre il motore già compilato. Se manca lo prepara `update_lists`; fino ad
    /// allora vale la sola lista interna.
    pub fn load(profile: &Path) -> Self {
        let engine = cache(profile).and_then(|file| runtime::open_engine(&file));
        Self {
            domains: Arc::new(lists::domains(profile)),
            engine: Arc::new(RwLock::new(engine)),
            settings: Arc::default(),
            profile: Arc::new(profile.to_path_buf()),
            seed: lists::session_seed(),
        }
    }

    /// Scarica le liste vecchie o mancanti e ricompila il motore se serve.
    /// Blocca il chiamante: va eseguita in un thread a parte.
    pub fn update_lists(&self, profile: &Path) {
        let before = cache(profile);
        lists::refresh(profile, || {
            self.settings.lock().is_ok_and(|s| s.choice.lists_off)
        });
        let Some(file) = cache(profile) else { return };
        let ready = self.engine.read().is_ok_and(|e| e.is_some());
        if ready && before.as_ref() == Some(&file) {
            sweep(&file);
            return;
        }
        // Un'altra finestra può averlo già compilato.
        let engine = runtime::open_engine(&file).unwrap_or_else(|| {
            let built = compile(profile);
            let saved = lists::save(&file, &built.serialize()).is_ok();
            // Se il disco non collabora il motore resta in memoria.
            saved
                .then(|| runtime::open_engine(&file))
                .flatten()
                .unwrap_or(built)
        });
        let old = self
            .engine
            .write()
            .ok()
            .and_then(|mut slot| slot.replace(engine));
        // Il vecchio file si può cancellare solo dopo averlo chiuso.
        drop(old);
        sweep(&file);
    }

    /// Vero se cambia la lista dei cookie: il motore va preparato di nuovo con
    /// `update_lists`, in un thread a parte.
    pub fn configure(&self, raw: &str) -> bool {
        let Some(choice) = Choice::parse(raw) else {
            return false;
        };
        let changed = choice
            .cookies
            .is_some_and(|on| lists::set_cookies(&self.profile, on));
        if let Ok(mut settings) = self.settings.lock() {
            settings.choice = choice;
        }
        changed
    }

    /// Vero se cambia lo script contro l'impronta: va dato a tutte le viste.
    pub fn configure_sites(&self, raw: &str) -> bool {
        let Some(prefs) = SitePrefs::parse(raw) else {
            return false;
        };
        let Ok(mut settings) = self.settings.lock() else {
            return false;
        };
        let changed = settings.sites.document_script(self.seed) != prefs.document_script(self.seed);
        settings.sites = prefs;
        changed
    }

    /// Script eseguito all'inizio di ogni documento delle pagine.
    pub fn document_script(&self) -> String {
        self.settings
            .lock()
            .map(|s| s.sites.document_script(self.seed))
            .unwrap_or_default()
    }

    /// Vero se la pagina all'indirizzo `url` può eseguire JavaScript.
    pub fn script_allowed(&self, url: &str) -> bool {
        let Some(name) = host(url) else {
            return true;
        };
        self.settings
            .lock()
            .map_or(true, |s| s.sites.script_allowed(&name))
    }

    #[cfg(test)]
    pub fn count(&self) -> u64 {
        self.settings.lock().map_or(0, |s| s.blocked)
    }

    /// Richieste bloccate per le pagine con lo stesso host di `page`.
    pub fn page_count(&self, page: &str) -> u64 {
        let Some(name) = host(page) else {
            return 0;
        };
        self.settings
            .lock()
            .map_or(0, |s| s.pages.get(&name).map_or(0, |entry| entry.0))
    }

    pub fn reset_page(&self, page: &str) {
        if let Some(name) = host(page)
            && let Ok(mut settings) = self.settings.lock()
        {
            settings.pages.remove(&name);
        }
    }

    /// Totale dall'avvio e i 20 domini più bloccati.
    pub fn stats(&self) -> (u64, Vec<(String, u64)>) {
        let Ok(settings) = self.settings.lock() else {
            return (0, Vec::new());
        };
        let mut top: Vec<_> = settings
            .domains
            .iter()
            .map(|(domain, count)| (domain.clone(), *count))
            .collect();
        top.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        top.truncate(20);
        (settings.blocked, top)
    }

    /// `(blocco attivo, liste estese attive)` per le pagine di `host`.
    fn active(&self, host: &str) -> (bool, bool) {
        self.settings.lock().map_or((false, false), |s| {
            let on = !s.choice.off && !s.choice.allowed_sites.contains(site(host));
            (on, on && !s.choice.lists_off)
        })
    }

    /// `kind` è il tipo di risorsa con i nomi di `adblock`: `script`, `image`…
    pub fn blocks(&self, request: &str, page: &str, kind: &str) -> bool {
        let Some(target) = host(request) else {
            return false;
        };
        let origin = host(page).unwrap_or_default();
        // Immagini spente per il sito: non contano come pubblicità bloccate.
        if kind == "image"
            && !origin.is_empty()
            && self
                .settings
                .lock()
                .is_ok_and(|s| !s.sites.images_allowed(&origin))
        {
            return true;
        }
        let (on, extended) = self.active(&origin);
        if !on {
            return false;
        }
        // La lista interna non blocca mai un sito su se stesso, e le eccezioni
        // delle liste estese non la annullano.
        let builtin =
            site(&target) != site(&origin) && suffix(&target, |n| self.domains.contains(n));
        if !builtin && !(extended && self.listed(request, &origin, kind)) {
            return false;
        }
        if let Ok(mut settings) = self.settings.lock() {
            settings.record(&origin, site(&target));
        }
        true
    }

    fn listed(&self, request: &str, origin: &str, kind: &str) -> bool {
        let source = if origin.is_empty() {
            String::new()
        } else {
            format!("https://{origin}/")
        };
        let Ok(request) = Request::new(request, &source, kind, "get") else {
            return false;
        };
        self.engine.read().is_ok_and(|engine| {
            engine
                .as_ref()
                .is_some_and(|e| e.check_network_request(&request).should_block())
        })
    }

    /// Regole estetiche di una pagina. `None` se lì il blocco è spento.
    pub fn cosmetic(&self, page: &str) -> Option<Cosmetic> {
        let host = host(page)?;
        if !self.active(&host).1 {
            return None;
        }
        let found = self
            .engine
            .read()
            .ok()?
            .as_ref()?
            .url_cosmetic_resources(page);
        Some(Cosmetic {
            host,
            selectors: found.hide_selectors.into_iter().collect(),
            generic: !found.generichide,
        })
    }

    /// Regole generiche per le classi e gli id presenti nella pagina.
    /// `names` arriva dalla pagina: `{"c": [classi], "i": [id]}`, con limiti.
    pub fn cosmetic_names(&self, page: &str, names: &str) -> Option<Cosmetic> {
        #[derive(serde::Deserialize)]
        struct Names {
            c: Vec<String>,
            i: Vec<String>,
        }
        if names.len() > MAX_MESSAGE {
            return None;
        }
        let names: Names = serde_json::from_str(names).ok()?;
        let host = host(page)?;
        if names.c.len() + names.i.len() > MAX_NAMES || !self.active(&host).1 {
            return None;
        }
        let guard = self.engine.read().ok()?;
        let engine = guard.as_ref()?;
        let found = engine.url_cosmetic_resources(page);
        if found.generichide {
            return None;
        }
        let selectors = engine.hidden_class_id_selectors(&names.c, &names.i, &found.exceptions);
        (!selectors.is_empty()).then_some(Cosmetic {
            host,
            selectors,
            generic: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://news.example.org/";

    fn with_lists(profile: &Path, text: &str) -> Blocker {
        // Entrambi i file presenti e recenti: i test non toccano mai la rete.
        let folder = lists::folder(profile);
        lists::save(&folder.join("easylist.txt"), text.as_bytes()).unwrap();
        lists::save(&folder.join("easyprivacy.txt"), b"[Adblock]\n").unwrap();
        let blocker = Blocker::load(profile);
        blocker.update_lists(profile);
        blocker
    }

    fn engines(profile: &Path) -> usize {
        std::fs::read_dir(lists::folder(profile))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("engine-"))
            .count()
    }

    #[test]
    fn blocks_listed_third_parties_only() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("blocklist.txt"),
            "0.0.0.0 ads.test # mio\n",
        )
        .unwrap();
        let blocker = Blocker::load(temp.path());
        assert!(blocker.blocks("https://stats.g.doubleclick.net/x", PAGE, "script"));
        assert!(blocker.blocks("https://ads.test/x", PAGE, "image"));
        assert!(!blocker.blocks("https://cdn.example.org/x", PAGE, "script"));
        assert!(!blocker.blocks("https://notdoubleclick.net/x", PAGE, "script"));
        assert!(!blocker.blocks(
            "https://www.hotjar.com/app.js",
            "https://insights.hotjar.com/",
            "script"
        ));
        blocker.configure(r#"{"on":true,"off":["www.example.org"]}"#);
        assert!(!blocker.blocks("https://doubleclick.net/x", PAGE, "script"));
        blocker.configure(r#"{"on":false,"off":[]}"#);
        assert!(!blocker.blocks("https://doubleclick.net/x", PAGE, "script"));
        assert_eq!(blocker.count(), 2);
    }

    #[test]
    fn network_rules_follow_path_type_party_and_exceptions() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = with_lists(
            temp.path(),
            "[Adblock Plus 2.0]\n/ads/*.js$script\n@@||example.org/ads/player.js$script\n\
             ||widget.test^$third-party\n||pics.test^$image\n||cdn.test^$domain=other.test\n\
             ||annullata.test^\n||annullata.test^$badfilter\n",
        );
        let hit = |url, kind| blocker.blocks(url, PAGE, kind);
        // Percorso, anche dal dominio del sito, ma solo per il tipo indicato.
        assert!(hit("https://news.example.org/ads/top.js", "script"));
        assert!(!hit("https://news.example.org/ads/top.js", "image"));
        assert!(!hit("https://news.example.org/leads.js", "script"));
        // Eccezione @@.
        assert!(!hit("https://example.org/ads/player.js", "script"));
        // `$third-party`: mai per il sito stesso.
        assert!(hit("https://a.widget.test/x", "sub_frame"));
        assert!(!blocker.blocks("https://a.widget.test/x", "https://widget.test/", "script"));
        assert!(hit("https://pics.test/1.png", "image"));
        assert!(!hit("https://pics.test/1.js", "script"));
        // `$domain` guarda la pagina, `$badfilter` annulla la regola.
        assert!(!hit("https://cdn.test/x", "script"));
        assert!(blocker.blocks("https://cdn.test/x", "https://a.other.test/", "script"));
        assert!(!hit("https://annullata.test/x", "script"));
        // Indirizzi strani: mai bloccati e mai un errore.
        for odd in [
            "",
            "data:text/html,x",
            "blob:https://a.test/1",
            "https://",
            "è",
        ] {
            assert!(!hit(odd, "script"), "{odd}");
        }
        assert!(!blocker.blocks("https://cdn.test/x", "", "script"));
    }

    #[test]
    fn uses_saved_lists_unless_disabled() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = with_lists(
            temp.path(),
            "[Adblock]\n||extra.test^\n@@||doubleclick.net^\nexample.org##.banner\n",
        );
        assert!(blocker.blocks("https://a.extra.test./x", PAGE, "script"));
        // L'eccezione non tocca la lista interna.
        assert!(blocker.blocks("https://doubleclick.net/x", PAGE, "script"));
        blocker.configure(r#"{"on":true,"off":[],"lists":false}"#);
        assert!(!blocker.blocks("https://extra.test/x", PAGE, "script"));
        assert!(blocker.blocks("https://doubleclick.net/x", PAGE, "script"));
        assert_eq!(blocker.cosmetic(PAGE), None);
        blocker.configure(r#"{"on":true,"off":["example.org"]}"#);
        assert!(!blocker.blocks("https://extra.test/x", PAGE, "script"));
        assert_eq!(blocker.cosmetic(PAGE), None);
        assert_eq!(blocker.cosmetic_names(PAGE, r#"{"c":[],"i":[]}"#), None);
        blocker.configure(r#"{"on":true,"off":[]}"#);
        assert!(blocker.blocks("https://extra.test/x", PAGE, "script"));
        assert!(blocker.cosmetic(PAGE).is_some());
    }

    #[test]
    fn cosmetic_selectors_match_the_site() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = with_lists(
            temp.path(),
            "[Adblock Plus 2.0]\nexample.org##.banner\naltro.test##.solo-altro\n\
             ##.ad-box\n###sponsor\n##div[data-ad]\nexample.org#@#.ad-box\n\
             @@||pulito.test^$generichide\n",
        );
        let here = blocker.cosmetic(PAGE).unwrap();
        assert_eq!(here.host, "news.example.org");
        assert!(here.generic);
        assert!(here.selectors.contains(&".banner".to_owned()));
        assert!(here.selectors.contains(&"div[data-ad]".to_owned()));
        assert!(!here.selectors.contains(&".solo-altro".to_owned()));
        // Classi e id: solo quelli presenti, tolte le eccezioni del sito.
        let names = r#"{"c":["ad-box","testo"],"i":["sponsor"]}"#;
        let found = blocker.cosmetic_names(PAGE, names).unwrap();
        assert_eq!(found.selectors, ["#sponsor"]);
        let other = blocker
            .cosmetic_names("https://altro.test/", names)
            .unwrap();
        assert_eq!(other.selectors, [".ad-box", "#sponsor"]);
        assert!(!blocker.cosmetic("https://pulito.test/").unwrap().generic);
        assert_eq!(blocker.cosmetic_names("https://pulito.test/", names), None);
        // Messaggi rotti, vuoti o enormi.
        for bad in ["", "[]", "{}", r#"{"c":[1],"i":[]}"#, r#"{"c":[],"i":[]}"#] {
            assert_eq!(blocker.cosmetic_names(PAGE, bad), None, "{bad}");
        }
        let many = serde_json::json!({"c": vec!["ad-box"; MAX_NAMES + 1], "i": []}).to_string();
        assert_eq!(blocker.cosmetic_names("https://altro.test/", &many), None);
        assert_eq!(blocker.cosmetic("about:blank"), None);
    }

    #[test]
    fn keeps_one_compiled_engine_and_recovers() {
        let temp = tempfile::tempdir().unwrap();
        let first = with_lists(temp.path(), "[Adblock]\n||uno.test^\n");
        assert_eq!(engines(temp.path()), 1);
        // Un nuovo avvio usa subito il file, senza ricompilare.
        let second = Blocker::load(temp.path());
        assert!(second.blocks("https://uno.test/x", PAGE, "script"));
        // Lista nuova mentre l'altra finestra usa ancora il vecchio motore.
        let next = with_lists(temp.path(), "[Adblock]\n||due.test^\n||tre.test^\n");
        assert!(next.blocks("https://due.test/x", PAGE, "script"));
        assert!(first.blocks("https://uno.test/x", PAGE, "script"));
        drop((first, second));
        next.update_lists(temp.path());
        assert_eq!(engines(temp.path()), 1);
        drop(next);
        // File rovinato: si riparte dalle liste.
        let file = cache(temp.path()).unwrap();
        std::fs::write(&file, b"rotto").unwrap();
        let again = Blocker::load(temp.path());
        assert!(!again.blocks("https://due.test/x", PAGE, "script"));
        again.update_lists(temp.path());
        assert!(again.blocks("https://due.test/x", PAGE, "script"));
    }

    #[test]
    fn answers_while_the_engine_is_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = with_lists(temp.path(), "[Adblock]\n||uno.test^\n##.ad-box\n");
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        assert!(blocker.blocks("https://uno.test/x", PAGE, "script"));
                        assert!(blocker.cosmetic(PAGE).is_some());
                    }
                });
            }
            scope.spawn(|| {
                for n in 0..5 {
                    let text = format!("[Adblock]\n||uno.test^\n||n{n}.test^\n");
                    let file = lists::folder(temp.path()).join("easylist.txt");
                    lists::save(&file, text.as_bytes()).unwrap();
                    // Come un altro avvio: il file cambia sotto il motore aperto.
                    *blocker.engine.write().unwrap() = Some(compile(temp.path()));
                    blocker.update_lists(temp.path());
                }
            });
        });
    }

    #[test]
    fn counts_per_page_and_domain() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = Blocker::load(temp.path());
        blocker.blocks("https://a.doubleclick.net/x", PAGE, "image");
        blocker.blocks("https://b.doubleclick.net/x", PAGE, "image");
        blocker.blocks(
            "https://hotjar.com/x",
            "https://other.example.com/",
            "script",
        );
        assert_eq!(blocker.page_count("https://news.example.org/altra"), 2);
        let (total, top) = blocker.stats();
        assert_eq!(total, 3);
        assert_eq!(top[0], ("doubleclick.net".to_owned(), 2));
        blocker.reset_page(PAGE);
        assert_eq!(blocker.page_count(PAGE), 0);
        assert_eq!(blocker.stats().0, 3);
    }

    #[test]
    fn keeps_counters_bounded() {
        let mut settings = Settings::default();
        for n in 0..5000 {
            settings.record(&format!("p{n}.test"), &format!("d{n}.test"));
        }
        assert_eq!(settings.pages.len(), MAX_PAGES);
        assert!(settings.pages.contains_key("p4999.test"));
        assert!(settings.domains.len() <= MAX_DOMAINS);
    }

    #[test]
    #[ignore = "scarica le liste vere dalla rete"]
    fn downloads_real_lists() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = Blocker::load(temp.path());
        blocker.update_lists(temp.path());
        for (name, _) in lists::SOURCES {
            assert!(lists::folder(temp.path()).join(name).exists(), "{name}");
        }
        let time = std::time::Instant::now();
        let again = Blocker::load(temp.path());
        println!("apertura: {:?}", time.elapsed());
        let time = std::time::Instant::now();
        let found = again.cosmetic("https://www.repubblica.it/").unwrap();
        println!(
            "{} selettori in {:?}",
            found.selectors.len(),
            time.elapsed()
        );
        let time = std::time::Instant::now();
        for n in 0..1000 {
            again.blocks(&format!("https://cdn{n}.test/a/b/{n}.js"), PAGE, "script");
        }
        println!("mille richieste: {:?}", time.elapsed());
        let file = cache(temp.path()).unwrap();
        println!("motore: {} byte", std::fs::metadata(file).unwrap().len());
        assert!(again.blocks(
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            PAGE,
            "script"
        ));
        assert!(found.selectors.len() > 100);
    }
}
