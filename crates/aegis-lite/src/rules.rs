//! Liste di blocco nel formato dei "content blocker" di WebKit.
use crate::blocker::{Hide, Plain};
use serde_json::{Value, json};

/// WebKit rifiuta le liste oltre 150.000 regole.
const LIMIT: usize = 149_000;

/// Il dominio stesso e i suoi sottodomini, con qualsiasi schema.
fn filter(domain: &str) -> Option<String> {
    let safe = !domain.is_empty()
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    safe.then(|| {
        format!(
            "^[^:]+:(//)?([^/?#]*\\.)?{}[:/]",
            domain.replace('.', "\\.")
        )
    })
}

fn rule(domain: &str, action: &str) -> Option<Value> {
    Some(json!({
        "trigger": {"url-filter": filter(domain)?, "load-type": ["third-party"]},
        "action": {"type": action},
    }))
}

fn ignore(site: &str) -> Value {
    json!({
        "trigger": {"url-filter": ".*", "if-domain": [format!("*{site}")]},
        "action": {"type": "ignore-previous-rules"},
    })
}

fn hide(rule: &Hide) -> Value {
    let stars =
        |sites: &[String]| -> Vec<String> { sites.iter().map(|s| format!("*{s}")).collect() };
    let mut trigger = json!({"url-filter": ".*"});
    // WebKit rifiuta l'intera lista se le due condizioni compaiono insieme.
    if !rule.sites.is_empty() {
        trigger["if-domain"] = json!(stars(&rule.sites));
    } else if !rule.except.is_empty() {
        trigger["unless-domain"] = json!(stars(&rule.except));
    }
    json!({
        "trigger": trigger,
        "action": {"type": "css-display-none", "selector": rule.selector},
    })
}

/// L'ordine conta: ogni eccezione annulla solo le regole che la precedono. Prima
/// i selettori generici con i siti che li escludono, poi quelli dei singoli siti,
/// poi la rete; la lista interna viene dopo le eccezioni delle liste estese.
pub fn encode(plain: &Plain) -> String {
    let mut out: Vec<Value> = Vec::new();
    let reserved = plain.builtin.len()
        + plain.off_sites.len()
        + plain.no_images.len()
        + plain.exceptions.len()
        + plain.specific_only.len();
    let room = LIMIT.saturating_sub(reserved);
    // Se lo spazio non basta, il blocco della rete viene prima dell'estetica.
    let space = room.saturating_sub(plain.listed.len());
    let (generic, specific): (Vec<_>, Vec<_>) = plain
        .hide
        .iter()
        .take(space)
        .partition(|h| h.sites.is_empty());
    out.extend(generic.into_iter().map(hide));
    out.extend(plain.specific_only.iter().map(|s| ignore(s)));
    out.extend(specific.into_iter().map(hide));
    out.extend(
        plain
            .listed
            .iter()
            .filter_map(|d| rule(d, "block"))
            .take(room),
    );
    out.extend(
        plain
            .exceptions
            .iter()
            .filter_map(|d| rule(d, "ignore-previous-rules")),
    );
    out.extend(plain.builtin.iter().filter_map(|d| rule(d, "block")));
    out.extend(
        plain
            .off_sites
            .iter()
            .filter(|s| filter(s).is_some())
            .map(|s| ignore(s)),
    );
    // Per ultime: nessuna eccezione le annulla.
    out.extend(
        plain
            .no_images
            .iter()
            .filter(|s| filter(s).is_some())
            .map(|s| {
                json!({
                    "trigger": {
                        "url-filter": ".*",
                        "resource-type": ["image"],
                        "if-domain": [format!("*{s}")],
                    },
                    "action": {"type": "block"},
                })
            }),
    );
    Value::Array(out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_order_and_skips_unsafe_names() {
        let plain = Plain {
            listed: vec!["ads.test".into(), "a(b.test".into()],
            exceptions: vec!["ok.ads.test".into()],
            builtin: vec!["track.test".into()],
            off_sites: vec!["news.test".into()],
            ..Plain::default()
        };
        let rules: Vec<Value> = serde_json::from_str(&encode(&plain)).unwrap();
        let actions: Vec<_> = rules
            .iter()
            .map(|r| r["action"]["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            actions,
            [
                "block",
                "ignore-previous-rules",
                "block",
                "ignore-previous-rules"
            ]
        );
        assert_eq!(
            rules[0]["trigger"]["url-filter"],
            "^[^:]+:(//)?([^/?#]*\\.)?ads\\.test[:/]"
        );
        assert_eq!(rules[3]["trigger"]["if-domain"][0], "*news.test");
        let images = Plain {
            off_sites: vec!["news.test".into()],
            no_images: vec!["img.test".into(), "a(b".into()],
            ..Plain::default()
        };
        let rules: Vec<Value> = serde_json::from_str(&encode(&images)).unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1]["trigger"]["resource-type"][0], "image");
        assert_eq!(rules[1]["trigger"]["if-domain"][0], "*img.test");
        assert_eq!(rules[1]["action"]["type"], "block");
    }

    #[test]
    fn cosmetic_rules_come_first_and_stay_in_the_limit() {
        let one = |selector: &str, sites: &[&str], except: &[&str]| Hide {
            selector: selector.into(),
            sites: sites.iter().map(|s| s.to_string()).collect(),
            except: except.iter().map(|s| s.to_string()).collect(),
        };
        let mut plain = Plain {
            listed: vec!["ads.test".into()],
            hide: vec![one(".b", &["uno.test"], &[]), one(".a", &[], &["due.test"])],
            specific_only: vec!["quieto.test".into()],
            ..Plain::default()
        };
        let rules: Vec<Value> = serde_json::from_str(&encode(&plain)).unwrap();
        assert_eq!(rules.len(), 4);
        assert_eq!(rules[0]["action"]["selector"], ".a");
        assert_eq!(rules[0]["trigger"]["unless-domain"][0], "*due.test");
        assert_eq!(rules[1]["action"]["type"], "ignore-previous-rules");
        assert_eq!(rules[2]["trigger"]["if-domain"][0], "*uno.test");
        assert_eq!(rules[2]["action"]["type"], "css-display-none");
        assert_eq!(rules[3]["action"]["type"], "block");
        plain.listed = (0..LIMIT).map(|n| format!("d{n}.test")).collect();
        let rules: Vec<Value> = serde_json::from_str(&encode(&plain)).unwrap();
        assert_eq!(rules.len(), LIMIT);
        assert!(
            rules
                .iter()
                .all(|r| r["action"]["type"] != "css-display-none")
        );
    }
}
