# Firma i pacchetti di una release presenti in una cartella e ricontrolla le firme.
# Uso: installer\sign-release.ps1 [-Folder dist] [-Version 0.20.0]
param([string]$Folder = '.', [string]$Version)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$Folder = (Resolve-Path -LiteralPath $Folder).Path
if (!$Version) {
    $manifest = Get-Content -LiteralPath (Join-Path $root 'crates\aegis-desktop\Cargo.toml') -Raw
    $Version = [regex]::Match($manifest, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
}
$Version = $Version -replace '^v', ''

# La versione firmata deve essere quella dei sorgenti del rilascio: il programma
# la confronta con il tag per offrire gli aggiornamenti.
foreach ($crate in 'aegis-desktop', 'aegis-lite') {
    $text = Get-Content -LiteralPath (Join-Path $root "crates\$crate\Cargo.toml") -Raw
    $own = [regex]::Match($text, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    if ($own -ne $Version) { throw "$crate dichiara la versione $own, non $Version" }
}

# I nomi devono coincidere con ASSET, DEB e APPIMAGE in update.rs.
$names = 'AegisBrowser-Setup.exe', 'AegisBrowser-linux-amd64.deb', 'AegisBrowser-linux-x86_64.AppImage', 'AegisBrowser-macos.dmg'
$found = @($names | Where-Object { Test-Path -LiteralPath (Join-Path $Folder $_) -PathType Leaf })
if (!$found.Count) { throw "Nessun pacchetto da firmare in $Folder" }
foreach ($name in $found) {
    $file = Join-Path $Folder $name
    if ($name -like '*.exe') {
        # Un setup rimasto da una versione precedente non va firmato come nuovo.
        $built = "$((Get-Item -LiteralPath $file).VersionInfo.ProductVersion)".Trim()
        if ($built -ne $Version) { throw "$name contiene la versione '$built', non $Version" }
    }
    foreach ($action in 'sign', 'verify') {
        node (Join-Path $PSScriptRoot 'sign.cjs') $action $file $Version
        if ($LASTEXITCODE) { throw "Firma di $name non riuscita" }
    }
}
$missing = @($names | Where-Object { $_ -notin $found })
if ($missing.Count) { Write-Warning "Non presenti, quindi non firmati: $($missing -join ', ')" }
"Firmati $($found.Count) pacchetti per la versione $Version. Carica anche i file .sig nella release."
