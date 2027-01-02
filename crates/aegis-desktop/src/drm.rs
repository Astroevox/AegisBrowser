//! Siti con contenuti protetti (Spotify, Netflix…) che il motore non riproduce:
//! WebKitGTK non ha Widevine. Si cerca un browser installato che li riproduce e
//! lo si apre sull'indirizzo, su richiesta dell'utente. Uguale sui tre sistemi.
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;

/// Un browser trovato sul sistema.
pub struct Browser {
    pub name: &'static str,
    program: PathBuf,
    /// Su macOS si apre con `open -a`.
    app: bool,
}

/// Prima i browser con Widevine, nell'ordine in cui di solito si preferiscono.
#[cfg(target_os = "linux")]
const KNOWN: [(&str, &[&str], &str); 6] = [
    (
        "Brave",
        &["brave-browser", "brave", "brave-browser-stable"],
        "com.brave.Browser",
    ),
    (
        "Google Chrome",
        &["google-chrome-stable", "google-chrome"],
        "com.google.Chrome",
    ),
    (
        "Microsoft Edge",
        &["microsoft-edge-stable", "microsoft-edge"],
        "com.microsoft.Edge",
    ),
    (
        "Chromium",
        &["chromium", "chromium-browser"],
        "org.chromium.Chromium",
    ),
    (
        "Vivaldi",
        &["vivaldi-stable", "vivaldi"],
        "com.vivaldi.Vivaldi",
    ),
    (
        "Firefox",
        &["firefox", "firefox-esr"],
        "org.mozilla.firefox",
    ),
];

#[cfg(target_os = "linux")]
pub fn find() -> Option<Browser> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // Le app Flatpak espongono un comando con il loro nome.
    let mut flatpak = vec![PathBuf::from("/var/lib/flatpak/exports/bin")];
    if let Some(home) = dirs::home_dir() {
        flatpak.push(home.join(".local/share/flatpak/exports/bin"));
    }
    KNOWN.iter().find_map(|(name, commands, id)| {
        let program = commands
            .iter()
            .flat_map(|c| dirs.iter().map(move |d| d.join(c)))
            .chain(flatpak.iter().map(|d| d.join(id)))
            .find(|p| executable(p))?;
        Some(Browser {
            name,
            program,
            app: false,
        })
    })
}

#[cfg(target_os = "linux")]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(target_os = "macos")]
pub fn find() -> Option<Browser> {
    // Safari riproduce i contenuti protetti con FairPlay ed è sempre presente.
    const KNOWN: [(&str, &str); 6] = [
        ("Brave", "Brave Browser.app"),
        ("Google Chrome", "Google Chrome.app"),
        ("Microsoft Edge", "Microsoft Edge.app"),
        ("Firefox", "Firefox.app"),
        ("Vivaldi", "Vivaldi.app"),
        ("Safari", "Safari.app"),
    ];
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join("Applications"));
    }
    KNOWN.iter().find_map(|(name, bundle)| {
        let program = roots.iter().map(|r| r.join(bundle)).find(|p| p.is_dir())?;
        Some(Browser {
            name,
            program,
            app: true,
        })
    })
}

#[cfg(windows)]
pub fn find() -> Option<Browser> {
    const KNOWN: [(&str, &str); 4] = [
        (
            "Brave",
            r"BraveSoftware\Brave-Browser\Application\brave.exe",
        ),
        ("Google Chrome", r"Google\Chrome\Application\chrome.exe"),
        ("Microsoft Edge", r"Microsoft\Edge\Application\msedge.exe"),
        ("Firefox", r"Mozilla Firefox\firefox.exe"),
    ];
    let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
        .collect();
    KNOWN.iter().find_map(|(name, exe)| {
        let program = roots.iter().map(|r| r.join(exe)).find(|p| p.is_file())?;
        Some(Browser {
            name,
            program,
            app: false,
        })
    })
}

impl Browser {
    /// Apre l'indirizzo, solo `https://`. Il browser resta indipendente da Aegis.
    pub fn open(&self, url: &str) -> std::io::Result<()> {
        if !url.starts_with("https://") || url.len() > 8192 || url.contains(['\n', '\r']) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let mut command = if self.app {
            let mut c = std::process::Command::new("open");
            c.arg("-a").arg(&self.program);
            c
        } else {
            std::process::Command::new(&self.program)
        };
        command.arg(url).spawn().map(drop)
    }
}

/// Avviso per la barra: quale sistema manca e quale browser si può aprire.
pub fn notice(id: u64, system: &str) -> String {
    let system: String = system
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(60)
        .collect();
    format!(
        "drmBlocked({id},{},{})",
        serde_json::json!(system),
        serde_json::json!(find().map(|b| b.name))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_opened() {
        let browser = Browser {
            name: "Prova",
            program: PathBuf::from("programma-che-non-esiste"),
            app: false,
        };
        assert!(browser.open("file:///etc/passwd").is_err());
        assert!(browser.open("https://a.test/\n--flag").is_err());
        let text = notice(7, "com.widevine.alpha\");alert(1);//");
        assert!(text.starts_with(r#"drmBlocked(7,"com.widevine.alphaalert1","#));
    }
}
