//! Quali indirizzi si possono aprire: vale su tutti i sistemi.
use url::Url;

pub(crate) fn shell_origin(s: &str) -> bool {
    matches!(s, "http://aegis.localhost/" | "aegis://localhost/")
}

pub(crate) fn allowed(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !scheme.eq_ignore_ascii_case("https")
        || authority.is_empty()
        || authority.contains('@')
        || s.contains('\\')
        || s.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
/// Indirizzo ricevuto da Windows o dalla riga di comando. HTTP diventa HTTPS.
pub(crate) fn external(value: &str) -> Option<String> {
    let url = match value.get(..7) {
        Some(prefix) if prefix.eq_ignore_ascii_case("http://") => {
            format!("https://{}", &value[7..])
        }
        _ => value.to_owned(),
    };
    allowed(&url).then_some(url)
}

/// Nome da risolvere in anticipo mentre si scrive nella barra. La barra manda
/// solo siti già visitati o salvati e il motore di ricerca: nessun nome nuovo
/// parte verso il DNS prima che la persona prema Invio.
pub(crate) fn prefetch_host(value: &str) -> Option<&str> {
    let host = value.trim();
    let labels_ok = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    });
    (host.len() <= 253 && host.contains('.') && labels_ok).then_some(host)
}

/// Dove il motore usa il DNS del sistema, una risoluzione fatta prima riempie la
/// cache di sistema: la pagina poi non aspetta la risposta. Un thread per nome.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn resolve_later(host: &str) {
    use std::net::ToSocketAddrs;
    let target = (host.to_owned(), 443);
    std::thread::spawn(move || drop(target.to_socket_addrs()));
}

#[test]
fn prefetch_accepts_only_host_names() {
    assert_eq!(prefetch_host("duckduckgo.com"), Some("duckduckgo.com"));
    assert_eq!(prefetch_host(" www.example.org "), Some("www.example.org"));
    for bad in [
        "",
        "localhost",
        "a..b",
        "-a.com",
        "a b.com",
        "a.com/x",
        "user@a.com",
        "a.com:80",
    ] {
        assert_eq!(prefetch_host(bad), None, "{bad}");
    }
    assert_eq!(prefetch_host(&format!("{}.com", "a".repeat(64))), None);
}
