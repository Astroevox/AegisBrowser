# Compila il browser, crea AegisBrowser-Setup.exe nella cartella principale e lo firma.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

cargo build -p aegis-desktop --release --locked
if ($LASTEXITCODE) { throw 'Compilazione fallita.' }

$loader = Get-ChildItem target\release\build\webview2-com-sys-*\out\x64\WebView2Loader.dll, target\release\build\webview2-com-sys\*\out\x64\WebView2Loader.dll -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $loader) { throw 'WebView2Loader.dll non trovata.' }
Copy-Item $loader.FullName target\release -Force

$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 non trovato.' }
# Una firma vecchia non deve restare accanto al setup nuovo.
Remove-Item AegisBrowser-Setup.exe.sig -ErrorAction SilentlyContinue
& $iscc /Qp setup.iss
if ($LASTEXITCODE) { throw 'Creazione del setup fallita.' }

$wanted = [regex]::Match((Get-Content crates\aegis-desktop\Cargo.toml -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
$built = (Get-Item AegisBrowser-Setup.exe).VersionInfo.ProductVersion.Trim()
if ($built -ne $wanted) { throw "Il setup è $built ma Cargo.toml dice $wanted." }
node installer\sign.cjs sign AegisBrowser-Setup.exe $built
if ($LASTEXITCODE) { throw 'Firma del setup fallita.' }
"Creato e firmato AegisBrowser-Setup.exe $built"
