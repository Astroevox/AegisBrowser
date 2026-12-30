# Prova la sostituzione e il riavvio senza modificare il profilo in uso.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$compiler = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (!$compiler) { throw 'Inno Setup 6 non trovato' }
cargo build -p aegis-desktop --locked --features qa
if ($LASTEXITCODE) { throw 'Build del browser QA fallita' }
$exe = Get-Item -LiteralPath 'target\debug\aegis-desktop.exe'
$loader = Get-ChildItem target\debug\build\webview2-com-sys-*\out\x64\WebView2Loader.dll, target\debug\build\webview2-com-sys\*\out\x64\WebView2Loader.dll -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime | Select-Object -Last 1
if (!$loader) { throw 'WebView2Loader.dll non trovata' }
& $compiler /Q /DQA "/DLoader=$($loader.FullName)" /Otarget /FAegisUpdateQa setup.iss
if ($LASTEXITCODE) { throw 'Build del setup QA fallita' }

# Firma vera, controllata dallo stesso codice Rust del browser. La firma è legata
# al nome AegisUpdateQa.exe, quindi non vale per il pacchetto distribuito.
$qa = Get-Item -LiteralPath 'target\AegisUpdateQa.exe'
$wanted = [regex]::Match((Get-Content crates\aegis-desktop\Cargo.toml -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
node installer\sign.cjs sign $qa.FullName $wanted
if ($LASTEXITCODE) { throw 'Firma del setup QA fallita' }
$env:AEGIS_SIGNED_FILE = $qa.FullName
try { cargo test -p aegis-desktop --features qa update::tests::signed_file -- --ignored --exact }
finally { Remove-Item Env:AEGIS_SIGNED_FILE }
if ($LASTEXITCODE) { throw 'Firma rifiutata dal browser' }

# Usiamo un processo temporaneo al posto del browser per controllare che il
# setup aspetti la chiusura prima di scrivere nella cartella di destinazione.
$dest = Join-Path (Resolve-Path target).Path ('Aegis QA ' + [Guid]::NewGuid().ToString('N'))
$scratch = (Resolve-Path target).Path
$start = [DateTime]::UtcNow
$parent = Start-Process powershell.exe -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile -NonInteractive -Command "Start-Sleep -Seconds 5"'
$argsSetup = '/SP- /SILENT /NORESTART /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /SUPPRESSMSGBOXES /AEGISUPDATE=' + $parent.Id + ' /DIR="' + $dest + '"'
$previous = $env:TMP, $env:TEMP, $env:LOCALAPPDATA
try {
    $env:TMP = $env:TEMP = $env:LOCALAPPDATA = $scratch
    $setup = Start-Process 'target\AegisUpdateQa.exe' -WindowStyle Hidden -PassThru -ArgumentList $argsSetup
} finally {
    $env:TMP, $env:TEMP, $env:LOCALAPPDATA = $previous
}
$installed = Join-Path $dest 'aegis-browser.exe'
Start-Sleep -Milliseconds 1500
if (Test-Path -LiteralPath $installed) { throw 'Installazione iniziata prima della chiusura' }
if (!$setup.WaitForExit(60000)) { throw 'Timeout installazione QA' }
if ($setup.ExitCode -ne 0) { throw "Errore del setup $($setup.ExitCode)" }
if ((Get-FileHash -LiteralPath $installed).Hash -ne (Get-FileHash -LiteralPath $exe.FullName).Hash) {
    throw 'Eseguibile installato diverso da quello atteso'
}
# Il browser riaperto dal setup esegue la suite interna e termina da solo.
$limit = [DateTime]::UtcNow.AddSeconds(35)
do {
    Start-Sleep -Milliseconds 250
    $report = Get-ChildItem -LiteralPath $scratch -Filter 'AegisQA-*.json' -File |
        Where-Object { $_.LastWriteTimeUtc -ge $start -and $_.Length -gt 0 } | Select-Object -First 1
} until ($report -or [DateTime]::UtcNow -gt $limit)
if (!$report) { throw 'Riavvio di Aegis non rilevato dopo il setup' }
$result = Get-Content -Raw -Encoding UTF8 -LiteralPath $report.FullName | ConvertFrom-Json
if ($result.checks -lt 1 -or $result.errors.Count) { throw "Errore dopo il riavvio in $($report.Name)" }
Write-Output "Aggiornamento isolato e riavvio OK ($($result.checks) controlli)"
