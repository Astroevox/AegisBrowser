//! Regole di blocco in chiaro per WebKit, che non chiede richiesta per richiesta.
//!
//! Si leggono solo le forme che i content blocker rendono con esattezza: domini
//! di terze parti e selettori CSS semplici. Il resto si ignora: interpretarlo a
//! metà bloccherebbe più di quanto chiede la lista.
use crate::lists::{self, Choice, SitePrefs};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, RwLock},
};

/// Nomi ricevuti dalla pagina in una richiesta, come su Windows.
const MAX_NAMES: usize = 2000;
const MAX_MESSAGE: usize = 256 * 1024;

/// Un selettore da nascondere. Senza `sites` vale ovunque, tranne in `except`.
#[derive(Debug, PartialEq, Eq)]
pub struct Hide {
    pub selector: String,
    pub sites: Vec<String>,
    pub except: Vec<String>,
}

#[derive(Default)]
pub struct Plain {
    pub listed: Vec<String>,
    pub exceptions: Vec<String>,
    pub builtin: Vec<String>,
    pub off_sites: Vec<String>,
    pub hide: Vec<Hide>,
    /// Siti in cui le liste spengono i selettori generici (`$generichide`).
    pub specific_only: Vec<String>,
    /// Siti con le immagini spente: valgono anche con il blocco spento.
    pub no_images: Vec<String>,
}

/// Selettori generici legati a una classe o a un id. Non vanno nel foglio che
/// WebKit applica a ogni documento: decine di migliaia di selettori rallentano
/// ogni ricalcolo dello stile. La pagina manda le classi e gli id che contiene
/// e riceve solo i selettori che possono riguardarla, come fa Brave.
#[derive(Default)]
pub struct Generic {
    rules: Vec<(String, Vec<String>)>,
    /// "c" + classe o "i" + id → posizioni in `rules`.
    by_name: HashMap<String, Vec<u32>>,
    /// Siti senza regole generiche: blocco spento o `$generichide`.
    quiet: Vec<String>,
    active: bool,
}

/// Vero se `host` è `domain` o un suo sottodominio.
fn covers(domain: &str, host: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// La prima classe o il primo id fuori da parentesi, attributi e virgolette:
/// senza quel nome nel documento il selettore non trova nulla. `None` se non
/// c'è o se il selettore è troppo complesso per dirlo con certezza.
fn key(selector: &str) -> Option<String> {
    if selector.contains(['\\', ',']) {
        return None;
    }
    let bytes = selector.as_bytes();
    let (mut depth, mut quote) = (0u32, None::<u8>);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match (quote, b) {
            (Some(q), _) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'[' | b'(') => depth += 1,
            (None, b']' | b')') => depth = depth.checked_sub(1)?,
            (None, b'.' | b'#') if depth == 0 => {
                let name: String = selector[i + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    .collect();
                if name.is_empty() {
                    return None;
                }
                return Some(format!("{}{name}", if b == b'.' { 'c' } else { 'i' }));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

impl Generic {
    /// Separa da `hide` le regole generiche con una classe o un id.
    fn split(hide: &mut Vec<Hide>, quiet: Vec<String>) -> Self {
        let mut generic = Self {
            quiet,
            active: true,
            ..Self::default()
        };
        hide.retain(|rule| {
            if !rule.sites.is_empty() {
                return true;
            }
            let Some(name) = key(&rule.selector) else {
                return true;
            };
            let at = generic.rules.len() as u32;
            generic
                .rules
                .push((rule.selector.clone(), rule.except.clone()));
            generic.by_name.entry(name).or_default().push(at);
            false
        });
        generic
    }

    /// Selettori per le classi (`c`) e gli id (`i`) della pagina su `host`.
    fn matching(&self, host: &str, classes: &[String], ids: &[String]) -> Vec<String> {
        if !self.active || self.quiet.iter().any(|q| covers(q, host)) {
            return Vec::new();
        }
        let mut seen = HashSet::new();
        let names = classes
            .iter()
            .map(|c| format!("c{c}"))
            .chain(ids.iter().map(|i| format!("i{i}")));
        let mut out = Vec::new();
        for name in names {
            for &at in self.by_name.get(&name).into_iter().flatten() {
                let (selector, except) = &self.rules[at as usize];
                if seen.insert(at) && !except.iter().any(|e| covers(e, host)) {
                    out.push(selector.clone());
                }
            }
        }
        out
    }
}

#[derive(Clone)]
pub struct Blocker {
    domains: Arc<HashSet<String>>,
    choice: Arc<Mutex<Choice>>,
    sites: Arc<Mutex<SitePrefs>>,
    profile: Arc<std::path::PathBuf>,
    /// Cambia a ogni avvio: l'impronta protetta non resta uguale tra le sessioni.
    seed: u32,
    generic: Arc<RwLock<Generic>>,
}

fn sorted(names: HashSet<String>) -> Vec<String> {
    let mut names: Vec<_> = names.into_iter().collect();
    names.sort_unstable();
    names
}

fn domain_name(name: &str) -> bool {
    name.contains('.')
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Solo `||dominio^` e `@@||dominio^`, al più con `$third-party`.
fn names<'a>(lines: impl Iterator<Item = &'a str>) -> (HashSet<String>, HashSet<String>) {
    let mut block = HashSet::new();
    let mut allow = HashSet::new();
    let mut cancelled = Vec::new();
    for line in lines {
        let line = line.trim();
        let (exception, line) = match line.strip_prefix("@@") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let Some((domain, tail)) = line.strip_prefix("||").and_then(|l| l.split_once('^')) else {
            continue;
        };
        if !domain_name(domain) {
            continue;
        }
        let options = match tail.strip_prefix('$') {
            Some(options) => options,
            None if tail.is_empty() => "",
            None => continue,
        };
        let mut badfilter = false;
        let known = options.split(',').all(|option| {
            badfilter |= option == "badfilter";
            matches!(option, "" | "third-party" | "badfilter")
        });
        if !known {
            continue;
        }
        let domain = domain.to_ascii_lowercase();
        match (exception, badfilter) {
            (false, false) => drop(block.insert(domain)),
            (true, false) => drop(allow.insert(domain)),
            // `$badfilter` annulla la regola di blocco corrispondente.
            (false, true) => cancelled.push(domain),
            (true, true) => {}
        }
    }
    for domain in cancelled {
        block.remove(&domain);
    }
    (block, allow)
}

/// CSS che ogni WebKit supportato capisce, senza operatori propri delle liste.
fn plain_css(selector: &str) -> bool {
    const FOREIGN: [&str; 12] = [
        ":-abp-",
        ":has",
        ":matches-",
        ":min-text",
        ":others",
        ":remove",
        ":style",
        ":upward",
        ":watch-",
        ":xpath",
        ":nth-ancestor",
        ":contains",
    ];
    !selector.is_empty()
        && selector.is_ascii()
        && !selector.starts_with(['+', '^'])
        && !selector.contains(['{', '}'])
        && !FOREIGN.iter().any(|f| selector.contains(f))
}

/// Regole `##` con le eccezioni `#@#`, e i siti con `$generichide`.
fn cosmetics<'a>(lines: impl Iterator<Item = &'a str>) -> (Vec<Hide>, HashSet<String>) {
    let mut rules = Vec::new();
    let mut undo: BTreeMap<&str, HashSet<String>> = BTreeMap::new();
    let mut quiet = HashSet::new();
    for line in lines {
        let line = line.trim();
        if line.starts_with('!') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix("@@||")
            .and_then(|l| l.strip_suffix("^$generichide"))
        {
            if domain_name(name) {
                quiet.insert(name.to_ascii_lowercase());
            }
        } else if let Some((sites, selector)) = line.split_once("#@#") {
            // Un'eccezione senza sito, indicata con il vuoto, vale ovunque.
            undo.entry(selector)
                .or_default()
                .extend(sites.split(',').map(str::to_ascii_lowercase));
        } else if let Some((sites, selector)) = line.split_once("##")
            && plain_css(selector)
        {
            rules.push((sites, selector));
        }
    }
    let none = HashSet::new();
    let mut hide = Vec::new();
    for (list, selector) in rules {
        let undone = undo.get(selector).unwrap_or(&none);
        if undone.contains("") {
            continue;
        }
        let mut sites = Vec::new();
        let mut except = Vec::new();
        for name in list.split(',').filter(|n| !n.is_empty()) {
            let name = name.to_ascii_lowercase();
            match name.strip_prefix('~') {
                Some(name) => except.push(name.to_owned()),
                None => sites.push(name),
            }
        }
        let generic = sites.is_empty();
        if generic {
            except.extend(undone.iter().cloned());
            except.sort_unstable();
            // Un'eccezione che WebKit non sa esprimere: meglio perdere la regola.
            if !except.iter().all(|n| domain_name(n)) {
                continue;
            }
        } else {
            // WebKit non accetta siti inclusi ed esclusi nella stessa regola.
            if !except.is_empty() {
                continue;
            }
            sites.retain(|n| domain_name(n) && !undone.contains(n));
            if sites.is_empty() {
                continue;
            }
        }
        hide.push(Hide {
            selector: selector.to_owned(),
            sites,
            except,
        });
    }
    (hide, quiet)
}

impl Blocker {
    pub fn load(profile: &Path) -> Self {
        Self {
            domains: Arc::new(lists::domains(profile)),
            choice: Arc::default(),
            sites: Arc::default(),
            profile: Arc::new(profile.to_path_buf()),
            seed: lists::session_seed(),
            generic: Arc::default(),
        }
    }

    /// Risposta a `cosmetic` (senza nomi) e a `cosmetic:{"c":[…],"i":[…]}`.
    /// `None` se non c'è nulla da dire alla pagina. L'host è quello della vista.
    pub fn cosmetic(&self, host: &str, names: Option<&str>) -> Option<(Vec<String>, bool)> {
        #[derive(serde::Deserialize)]
        struct Names {
            c: Vec<String>,
            i: Vec<String>,
        }
        let generic = self.generic.read().ok()?;
        let on = generic.active && !generic.quiet.iter().any(|q| covers(q, host));
        let Some(names) = names else {
            // Le regole dei singoli siti le applica WebKit: qui si avvia solo la raccolta.
            return on.then(|| (Vec::new(), true));
        };
        if !on || names.len() > MAX_MESSAGE {
            return None;
        }
        let names: Names = serde_json::from_str(names).ok()?;
        if names.c.len() + names.i.len() > MAX_NAMES {
            return None;
        }
        let found = generic.matching(host, &names.c, &names.i);
        (!found.is_empty()).then_some((found, true))
    }

    /// Blocca il chiamante: va eseguita in un thread a parte.
    pub fn update_lists(&self, profile: &Path) {
        lists::refresh(profile, || self.choice.lock().is_ok_and(|c| c.lists_off));
    }

    /// Vero se cambia la lista dei cookie: va scaricata prima di rifare le regole.
    pub fn configure(&self, raw: &str) -> bool {
        let Some(new) = Choice::parse(raw) else {
            return false;
        };
        let changed = new
            .cookies
            .is_some_and(|on| lists::set_cookies(&self.profile, on));
        if let Ok(mut choice) = self.choice.lock() {
            *choice = new;
        }
        changed
    }

    /// `(immagini, script)`: vero se cambiano le regole delle immagini, da
    /// ricompilare, o lo script contro l'impronta, da dare a tutte le viste.
    pub fn configure_sites(&self, raw: &str) -> (bool, bool) {
        let Some(new) = SitePrefs::parse(raw) else {
            return (false, false);
        };
        let Ok(mut sites) = self.sites.lock() else {
            return (false, false);
        };
        let images = sites.no_images != new.no_images;
        let script = sites.document_script(self.seed) != new.document_script(self.seed);
        *sites = new;
        (images, script)
    }

    /// Script eseguito all'inizio di ogni documento delle pagine.
    pub fn document_script(&self) -> String {
        self.sites
            .lock()
            .map(|s| s.document_script(self.seed))
            .unwrap_or_default()
    }

    /// Vero se la pagina all'indirizzo `url` può eseguire JavaScript.
    pub fn script_allowed(&self, url: &str) -> bool {
        let Some(host) = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_owned()))
        else {
            return true;
        };
        self.sites.lock().map_or(true, |s| s.script_allowed(&host))
    }

    /// `None` se il blocco è spento e nessun sito ha le immagini spente.
    pub fn plain(&self, profile: &Path) -> Option<Plain> {
        let no_images = sorted(self.sites.lock().ok()?.no_images.clone());
        let (lists_off, off_sites) = {
            let choice = self.choice.lock().ok()?;
            if choice.off {
                if let Ok(mut slot) = self.generic.write() {
                    *slot = Generic::default();
                }
                return (!no_images.is_empty()).then(|| Plain {
                    no_images,
                    ..Plain::default()
                });
            }
            (choice.lists_off, choice.allowed_sites.clone())
        };
        let text = if lists_off {
            Vec::new()
        } else {
            lists::texts(profile)
        };
        let lines = || text.iter().flat_map(|t| t.lines());
        let (listed, exceptions) = names(lines());
        let (mut hide, specific_only) = cosmetics(lines());
        let mut quiet: Vec<String> = specific_only.iter().cloned().collect();
        quiet.extend(off_sites.iter().cloned());
        let generic = Generic::split(&mut hide, quiet);
        if let Ok(mut slot) = self.generic.write() {
            *slot = generic;
        }
        Some(Plain {
            listed: sorted(listed),
            exceptions: sorted(exceptions),
            builtin: sorted(self.domains.as_ref().clone()),
            off_sites: sorted(off_sites),
            hide,
            specific_only: sorted(specific_only),
            no_images,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_safe_subset() {
        let list = "[Adblock Plus 2.0]\n! commento\n||Uno.test^\n||due.test^$third-party\n\
            @@||ok.uno.test^\n||tre.test^$script\n||quattro.test^$third-party,domain=a.com\n\
            ||cinque.test/banner^\n||sei.test^/x\n||sette.test\nexample.com##.ad\n\
            ||otto.*^\n/nove.test/\n||dieci.test^\n||dieci.test^$badfilter\n\
            @@||due.test^$script\n";
        let (block, allow) = names(list.lines());
        assert_eq!(sorted(block), ["due.test", "uno.test"]);
        assert_eq!(sorted(allow), ["ok.uno.test"]);
    }

    #[test]
    fn reads_plain_cosmetic_rules() {
        let list = "! nota ##.no\n##.ad\n##.tolto\n#@#.tolto\nnews.test#@#.ad\n\
            uno.test,due.test##.banner\ndue.test#@#.banner\n~tre.test###top\n\
            a.test,~b.a.test##.misto\nc.*##.jolly\nd.test##.x:has-text(Ad)\n\
            e.test##+js(noop)\nf.test#?#.y\ng.test##.z:style(top:0)\n##.w}{\n\
            @@||quieto.test^$generichide\n@@://10.0.0.$generichide\n";
        let (hide, quiet) = cosmetics(list.lines());
        let rule = |selector: &str, sites: &[&str], except: &[&str]| Hide {
            selector: selector.into(),
            sites: sites.iter().map(|s| s.to_string()).collect(),
            except: except.iter().map(|s| s.to_string()).collect(),
        };
        assert_eq!(
            hide,
            [
                rule(".ad", &[], &["news.test"]),
                rule(".banner", &["uno.test"], &[]),
                rule("#top", &[], &["tre.test"]),
            ]
        );
        assert_eq!(sorted(quiet), ["quieto.test"]);
    }

    #[test]
    fn generic_rules_are_indexed_by_class_and_id() {
        assert_eq!(key(".ad-box").as_deref(), Some("cad-box"));
        assert_eq!(key("div#top_ad > span").as_deref(), Some("itop_ad"));
        assert_eq!(
            key("a[href*=\".com/x\"] .sponsor").as_deref(),
            Some("csponsor")
        );
        assert_eq!(key("div:not(.x) > .y").as_deref(), Some("cy"));
        assert_eq!(key("a[href^=\"http://ads.\"]"), None);
        assert_eq!(key(".a,.b"), None);
        assert_eq!(key("iframe"), None);
        let list = "##.ad\n###banner\n##div.promo > a\n~safe.test##.cookie\n##a[href*=\"track\"]\n\
            uno.test##.solo\n@@||quiet.test^$generichide\n";
        let (mut hide, quiet) = cosmetics(list.lines());
        let generic = Generic::split(&mut hide, quiet.into_iter().collect());
        // Restano a WebKit solo i selettori senza nome e quelli dei singoli siti.
        let left: Vec<_> = hide.iter().map(|h| h.selector.as_str()).collect();
        assert_eq!(left, ["a[href*=\"track\"]", ".solo"]);
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            generic.matching(
                "www.news.test",
                &names(&["promo", "cookie", "ad", "ad"]),
                &names(&["banner"])
            ),
            ["div.promo > a", ".cookie", ".ad", "#banner"]
        );
        assert_eq!(
            generic.matching("a.safe.test", &names(&["cookie"]), &[]),
            Vec::<String>::new()
        );
        assert!(
            generic
                .matching("quiet.test", &names(&["ad"]), &[])
                .is_empty()
        );
        assert!(covers("news.test", "www.news.test") && !covers("news.test", "badnews.test"));
    }

    #[test]
    fn follows_the_choice_of_the_user() {
        let temp = tempfile::tempdir().unwrap();
        let file = lists::folder(temp.path()).join("easylist.txt");
        lists::save(&file, b"[Adblock]\n||extra.test^\n##.ad\n").unwrap();
        let blocker = Blocker::load(temp.path());
        let plain = blocker.plain(temp.path()).unwrap();
        // `.ad` non va nel foglio di WebKit: arriva solo alle pagine che hanno la classe.
        assert_eq!((plain.listed.len(), plain.hide.len()), (1, 0));
        let ad = Some(r#"{"c":["ad","altro"],"i":[]}"#);
        assert_eq!(blocker.cosmetic("news.test", None), Some((vec![], true)));
        assert_eq!(
            blocker.cosmetic("news.test", ad),
            Some((vec![".ad".to_owned()], true))
        );
        assert_eq!(
            blocker.cosmetic("news.test", Some(r#"{"c":["altro"],"i":[]}"#)),
            None
        );
        assert!(plain.builtin.contains(&"doubleclick.net".to_owned()));
        blocker.configure(r#"{"on":true,"off":["www.example.org"],"lists":false}"#);
        let plain = blocker.plain(temp.path()).unwrap();
        assert!(plain.listed.is_empty() && plain.hide.is_empty());
        assert_eq!(plain.off_sites, ["example.org"]);
        assert_eq!(blocker.cosmetic("www.example.org", None), None);
        blocker.configure(r#"{"on":false,"off":[]}"#);
        assert!(blocker.plain(temp.path()).is_none());
        assert_eq!(blocker.cosmetic("news.test", None), None);
        // Le immagini spente per sito restano anche senza blocco.
        assert_eq!(
            blocker.configure_sites(r#"{"js":["a.test"],"images":["img.test"]}"#),
            (true, false)
        );
        assert!(!blocker.script_allowed("https://www.a.test/x"));
        assert!(blocker.script_allowed("aegis://localhost/"));
        assert_eq!(
            blocker.configure_sites(r#"{"js":[],"images":["img.test"],"fp":["x.test"]}"#),
            (false, true)
        );
        assert!(blocker.document_script().contains(r#"["x.test"]"#));
        let plain = blocker.plain(temp.path()).unwrap();
        assert!(plain.builtin.is_empty());
        assert_eq!(plain.no_images, ["img.test"]);
        assert!(blocker.script_allowed("https://a.test/"));
    }
}
