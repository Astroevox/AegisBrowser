//! Installazione nativa. Questo modulo riceve soltanto il pacchetto della release
//! selezionata in Rust, mai un comando o un percorso proveniente dalla barra.
use super::{Event, Package, STORAGE, asset as name};
use std::{fs, path::Path, process::Command};

const INSTALL: &str = "Installazione non riuscita. Chiudi le altre finestre di Aegis e riprova.";

// Ogni finestra Windows è un processo distinto. Prima di chiudere quella che
// aggiorna, controlliamo che il setup possa sostituire l'eseguibile.
#[cfg(windows)]
fn window_lock(dir: &Path, exclusive: bool) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::create_dir_all(dir)?;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(if exclusive { 0 } else { 3 })
        .open(dir.join("windows.lock"))
}

#[cfg(windows)]
fn join_window(dir: &Path) -> std::io::Result<Option<fs::File>> {
    match window_lock(dir, false) {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.raw_os_error() == Some(32) => Err(std::io::Error::other(
            "Aggiornamento di Aegis in corso. Riprova tra poco.",
        )),
        // Una cache non scrivibile non deve impedire la normale navigazione.
        Err(_) => Ok(None),
    }
}

#[cfg(windows)]
pub(super) fn register_window() -> std::io::Result<Option<fs::File>> {
    match cache() {
        Some(dir) => join_window(&dir),
        None => Ok(None),
    }
}

#[cfg(windows)]
pub(super) fn exclusive() -> Result<fs::File, &'static str> {
    window_lock(&cache().ok_or(STORAGE)?, true).map_err(|e| {
        if e.raw_os_error() == Some(32) {
            "Chiudi le altre finestre di Aegis, anche quelle private, e riprova."
        } else {
            STORAGE
        }
    })
}

#[cfg(all(test, windows))]
#[test]
fn another_window_must_be_closed_before_handoff() {
    let dir = tempfile::tempdir().unwrap();
    let other = window_lock(dir.path(), false).unwrap();
    assert!(window_lock(dir.path(), true).is_err());
    drop(other);
    let updating = window_lock(dir.path(), true).unwrap();
    assert!(join_window(dir.path()).is_err());
    assert!(window_lock(dir.path(), true).is_err());
    drop(updating);
    assert!(join_window(dir.path()).unwrap().is_some());
}

#[cfg(all(test, windows))]
#[test]
fn setup_preserves_install_location_and_does_not_restart_windows() {
    let exe = Path::new(r"C:\Aegis personalizzato\aegis-browser.exe");
    let cmd = setup(Path::new(r"C:\Cache\AegisBrowser-Setup.exe"), exe);
    let args: Vec<_> = cmd.get_args().collect();
    for arg in [
        "/SILENT",
        "/NORESTART",
        "/NOCLOSEAPPLICATIONS",
        r"/DIR=C:\Aegis personalizzato",
    ] {
        assert!(args.contains(&std::ffi::OsStr::new(arg)));
    }
    let parent = format!("/AEGISUPDATE={}", std::process::id());
    assert!(args.contains(&std::ffi::OsStr::new(&parent)));
}

pub(super) fn apply(asset: &Package, send: impl Fn(Event)) -> Result<(), &'static str> {
    #[cfg(not(target_os = "linux"))]
    let exe = std::env::current_exe().map_err(|_| INSTALL)?;
    #[cfg(windows)]
    let dir = cache().ok_or(STORAGE)?;
    #[cfg(not(windows))]
    let dir = std::env::temp_dir();
    fs::create_dir_all(&dir).map_err(|_| STORAGE)?;
    let mut file = tempfile::Builder::new()
        .prefix("aegis-")
        .suffix(name())
        .tempfile_in(&dir)
        .map_err(|_| STORAGE)?;
    asset.download(file.as_file_mut(), |p| send(Event::Progress(p)))?;
    let path = file.into_temp_path();
    send(Event::Installing);
    #[cfg(windows)]
    {
        // Il setup continua dopo l'uscita del browser. Conserviamo un solo file,
        // eliminato all'avvio successivo, anche dopo un'installazione interrotta.
        let target = dir.join(name());
        path.persist(&target).map_err(|_| STORAGE)?;
        if let Err(error) = launch_setup(asset, &target, &exe) {
            let _ = fs::remove_file(target);
            return Err(error);
        }
    }
    #[cfg(target_os = "linux")]
    match appimage() {
        Some(target) => install_appimage(asset, &path, &target)?,
        None => install_deb(&path)?,
    }
    #[cfg(target_os = "macos")]
    install_dmg(&path, &exe, &asset.version)?;
    Ok(())
}

#[cfg(windows)]
fn launch_setup(asset: &Package, path: &Path, exe: &Path) -> Result<(), &'static str> {
    use std::os::windows::fs::OpenOptionsExt;
    // Impedisce scritture e sostituzioni fra la verifica su disco e l'avvio.
    let guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(|_| STORAGE)?;
    asset.copy_verified(&guard, std::io::sink(), |_| {})?;
    setup(path, exe).spawn().map_err(|_| INSTALL)?;
    Ok(())
}

#[cfg(windows)]
fn cache() -> Option<std::path::PathBuf> {
    Some(
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("AegisBrowser")
            .join("Updates"),
    )
}

#[cfg(windows)]
pub(super) fn cleanup() {
    if let Some(dir) = cache() {
        let _ = fs::remove_file(dir.join(name()));
    }
}

#[cfg(windows)]
fn setup(path: &Path, exe: &Path) -> Command {
    let mut command = Command::new(path);
    command.args([
        "/SP-",
        "/SILENT",
        "/NORESTART",
        "/NOCLOSEAPPLICATIONS",
        "/NORESTARTAPPLICATIONS",
    ]);
    command.arg(format!("/AEGISUPDATE={}", std::process::id()));
    if exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("aegis-browser.exe"))
        && let Some(dir) = exe.parent()
    {
        let mut dest = std::ffi::OsString::from("/DIR=");
        dest.push(dir);
        command.arg(dest);
    }
    command
}

/// File AppImage in uso: lo imposta il runtime di AppImage prima di avviare Aegis.
#[cfg(target_os = "linux")]
pub(super) fn appimage() -> Option<std::path::PathBuf> {
    let path = std::path::PathBuf::from(std::env::var_os("APPIMAGE")?);
    (path.is_absolute() && path.is_file()).then_some(path)
}

/// Sostituisce il file AppImage con quello nuovo, senza permessi di amministratore.
#[cfg(target_os = "linux")]
pub(super) fn install_appimage(
    asset: &Package,
    downloaded: &Path,
    target: &Path,
) -> Result<(), &'static str> {
    use std::os::unix::fs::PermissionsExt;
    const FOLDER: &str = "Non puoi aggiornare l’AppImage in questa cartella. Scarica la nuova versione dalla pagina delle release.";
    let dir = target.parent().ok_or(INSTALL)?;
    let mut next = tempfile::Builder::new()
        .prefix(".aegis-update-")
        .tempfile_in(dir)
        .map_err(|_| FOLDER)?;
    // Copia e ricontrolla: il file temporaneo può essere cambiato dopo il download.
    let source = fs::File::open(downloaded).map_err(|_| STORAGE)?;
    asset.copy_verified(source, next.as_file_mut(), |_| {})?;
    next.as_file()
        .set_permissions(fs::Permissions::from_mode(0o755))
        .map_err(|_| FOLDER)?;
    next.as_file().sync_all().map_err(|_| STORAGE)?;
    // La rinomina è atomica: la copia in uso resta montata finché Aegis non si chiude.
    next.persist(target).map_err(|_| FOLDER)?;
    Command::new(target).spawn().map_err(|_| INSTALL)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_deb(path: &Path) -> Result<(), &'static str> {
    // L'autorizzazione amministrativa viene chiesta da polkit, mai dalla pagina.
    let status = Command::new("/usr/bin/pkexec")
        .args(["/usr/bin/dpkg", "--install"])
        .arg(path)
        .status()
        .map_err(|_| "Per installare il pacchetto servono pkexec e dpkg.")?;
    if !status.success() {
        return Err("Installazione annullata o rifiutata dal gestore dei pacchetti.");
    }
    Command::new("/usr/bin/aegis")
        .spawn()
        .map_err(|_| INSTALL)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn install_dmg(path: &Path, exe: &Path, version: &str) -> Result<(), &'static str> {
    let app = exe
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or("Sposta AegisBrowser in Applicazioni e riprova.")?;
    let staging = tempfile::tempdir_in(app.parent().ok_or(INSTALL)?).map_err(
        |_| "Non puoi aggiornare Aegis in questa cartella. Spostalo in Applicazioni e riprova.",
    )?;
    let mount = tempfile::tempdir().map_err(|_| STORAGE)?;
    let run = |cmd: &mut Command| cmd.status().is_ok_and(|s| s.success());
    if !run(Command::new("/usr/bin/hdiutil")
        .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
        .arg(mount.path())
        .arg(path))
    {
        return Err(INSTALL);
    }
    let source = mount.path().join("AegisBrowser.app");
    let next = staging.path().join("AegisBrowser.app");
    let copied = run(Command::new("/usr/bin/ditto").arg(source).arg(&next));
    let detached = run(Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(mount.path()));
    if !detached {
        // Non attraversare un volume ancora montato durante la pulizia.
        let _ = mount.keep();
    }
    if !copied
        || !run(Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&next))
    {
        return Err(INSTALL);
    }
    let info = next.join("Contents/Info.plist");
    for (field, expected) in [
        ("CFBundleIdentifier", "io.github.astroplanet04.aegisbrowser"),
        (
            "CFBundleShortVersionString",
            version.trim_start_matches('v'),
        ),
    ] {
        let value = Command::new("/usr/bin/plutil")
            .args(["-extract", field, "raw", "-o", "-"])
            .arg(&info)
            .output()
            .map_err(|_| INSTALL)?;
        if !value.status.success() || String::from_utf8_lossy(&value.stdout).trim() != expected {
            return Err(INSTALL);
        }
    }
    let old = staging.path().join("previous.app");
    fs::rename(app, &old).map_err(|_| INSTALL)?;
    if fs::rename(&next, app).is_err() || !run(Command::new("/usr/bin/open").arg("-n").arg(app)) {
        if app.exists() {
            let _ = fs::rename(app, &next);
        }
        if fs::rename(&old, app).is_err() {
            let _ = staging.keep();
        }
        return Err(INSTALL);
    }
    Ok(())
}
