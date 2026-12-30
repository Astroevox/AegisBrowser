#!/usr/bin/env bash
# Crea l'AppImage dal binario già compilato. Si lancia dalla radice.
# Usa il WebKitGTK del sistema, come il pacchetto .deb: WebKit cerca i suoi
# processi di supporto in percorsi fissi e non si può spostare dentro l'AppImage.
set -euo pipefail
version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/aegis-lite/Cargo.toml)
root=target/AppDir
tool=target/appimagetool-1.9.1
runtime=target/appimage-runtime-20251108
rm -rf "$root" && mkdir -p "$root" dist

# Strumento ufficiale, versione fissa e impronta controllata.
if [ ! -x "$tool" ]; then
  curl -fsSL -o "$tool" \
    https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
  echo "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  $tool" | sha256sum -c -
  chmod +x "$tool"
fi
# Anche il runtime inserito nell'AppImage ha versione fissa: senza, lo strumento
# scaricherebbe ogni volta l'ultima build.
if [ ! -f "$runtime" ]; then
  curl -fsSL -o "$runtime" \
    https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
  echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $runtime" | sha256sum -c -
fi

install -Dm755 target/release/aegis "$root/usr/bin/aegis"
install -Dm644 crates/aegis-lite/packaging/aegis.png "$root/usr/share/icons/hicolor/512x512/apps/aegis.png"
install -Dm644 LICENSE "$root/usr/share/doc/aegis-browser/copyright"
install -Dm644 /dev/stdin "$root/usr/share/applications/aegis.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=AegisBrowser
Comment=Browser privato e leggero
Exec=aegis %u
Icon=aegis
Terminal=false
Categories=Network;WebBrowser;
MimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;
X-AppImage-Version=$version
DESKTOP
# appimagetool vuole icona e collegamento anche nella radice.
cp "$root/usr/share/applications/aegis.desktop" "$root/aegis.desktop"
cp crates/aegis-lite/packaging/aegis.png "$root/aegis.png"
ln -s aegis.png "$root/.DirIcon"
install -Dm755 /dev/stdin "$root/AppRun" <<'APPRUN'
#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/aegis" "$@"
APPRUN

# Senza FUSE sulle macchine della CI lo strumento si estrae e si esegue da sé.
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" "$root" dist/AegisBrowser-linux-x86_64.AppImage
chmod +x dist/AegisBrowser-linux-x86_64.AppImage
