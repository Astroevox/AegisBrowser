; La versione viene dall'exe compilato, quindi da Cargo.toml: non si scrive qui.
#ifdef QA
#define BrowserSource "target\debug\aegis-desktop.exe"
#define RestartArgs "--check-shell"
#else
#define BrowserSource "target\release\aegis-desktop.exe"
#define RestartArgs ""
#define Loader "target\release\WebView2Loader.dll"
#endif
#define AppVer GetStringFileInfo(BrowserSource, "ProductVersion")
[Setup]
#ifdef QA
AppId=AegisBrowserIsolatedQA
Uninstallable=no
CloseApplications=no
UsePreviousAppDir=no
DefaultDirName={localappdata}\AegisBrowserIsolatedQA
#else
; L'AppId resta quello della prima versione: cambiarlo romperebbe gli aggiornamenti.
AppId=AegisBrowserPreview
DefaultDirName={localappdata}\Programs\AegisBrowser
#endif
AppName=AegisBrowser
AppVersion={#AppVer}
VersionInfoVersion={#AppVer}.0
VersionInfoProductName=AegisBrowser
VersionInfoDescription=Installazione di AegisBrowser
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
OutputDir=.
OutputBaseFilename=AegisBrowser-Setup
WizardStyle=modern dark
SetupIconFile=installer\aegis.ico
WizardImageFile=installer\panel.bmp
WizardSmallImageFile=installer\badge.bmp
DisableWelcomePage=no
WizardSizePercent=110
Compression=lzma2/fast
[Messages]
WelcomeLabel1=Benvenuto in AegisBrowser
WelcomeLabel2=Il programma installerà AegisBrowser per il tuo account Windows.%n%nSe stai aggiornando il browser, chiudi le finestre di Aegis prima di continuare. I preferiti e le impostazioni restano nel tuo profilo.%n%nPer navigare serve Microsoft Edge WebView2 Runtime.
SelectDirLabel3=Scegli dove installare AegisBrowser.

[Setup]
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\aegis-browser.exe

[Languages]
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"
[Tasks]
Name: "desktopicon"; Description: "Crea un collegamento sul desktop"; Flags: unchecked
[Files]
[Registry]
#ifndef QA
; Rende Aegis selezionabile come browser predefinito. La scelta resta all'utente.
Root: HKCU; Subkey: "Software\Classes\AegisBrowserURL"; ValueType: string; ValueData: "AegisBrowser"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\AegisBrowserURL\DefaultIcon"; ValueType: string; ValueData: "{app}\aegis.ico"
Root: HKCU; Subkey: "Software\Classes\AegisBrowserURL\shell\open\command"; ValueType: string; ValueData: """{app}\aegis-browser.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\AegisBrowser"; ValueType: string; ValueData: "AegisBrowser"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\AegisBrowser\shell\open\command"; ValueType: string; ValueData: """{app}\aegis-browser.exe"""
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\AegisBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "AegisBrowser"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\AegisBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Browser AegisBrowser"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\AegisBrowser\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "AegisBrowserURL"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\AegisBrowser\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "AegisBrowserURL"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "AegisBrowser"; ValueData: "Software\Clients\StartMenuInternet\AegisBrowser\Capabilities"; Flags: uninsdeletevalue
#endif
[Code]
function OpenProcess(Access: Cardinal; Inherit: Boolean; Pid: Cardinal): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function IsAegisUpdate(): Boolean;
begin
  Result := WizardSilent and (StrToIntDef(ExpandConstant('{param:AEGISUPDATE|0}'), 0) > 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var Process: THandle;
begin
  Result := '';
  if not IsAegisUpdate() then exit;
  // Attendiamo solo il processo che ha richiesto il setup, senza terminarlo.
  Process := OpenProcess($00100000, False, StrToIntDef(ExpandConstant('{param:AEGISUPDATE|0}'), 0));
  if Process <> 0 then begin
    if WaitForSingleObject(Process, 30000) <> 0 then
      Result := 'Chiudi AegisBrowser e riprova.';
    CloseHandle(Process);
  end;
end;

function HasRuntime(Root: Integer; Path: String): Boolean;
var Version: String;
begin
  Result := RegQueryStringValue(Root, Path + '\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version)
    and (Version <> '') and (Version <> '0.0.0.0');
end;
function InitializeSetup(): Boolean;
var Code: Integer;
begin
  Result := True;
  if HasRuntime(HKLM32, 'SOFTWARE') or HasRuntime(HKCU, 'Software') then exit;
  if SuppressibleMsgBox('Manca Microsoft Edge WebView2 Runtime, necessario per navigare.' + #13#10 + 'Aprire la pagina di download?', mbConfirmation, MB_YESNO, IDNO) = IDYES then
    ShellExec('open', 'https://developer.microsoft.com/microsoft-edge/webview2/', '', '', SW_SHOWNORMAL, ewNoWait, Code);
end;
[InstallDelete]
Type: files; Name: "{app}\FUNZIONI.md"
; Collegamenti delle versioni chiamate «AegisBrowser Preview».
Type: files; Name: "{userprograms}\AegisBrowser Preview.lnk"
Type: files; Name: "{userdesktop}\AegisBrowser Preview.lnk"
[Files]
Source: "{#Loader}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BrowserSource}"; DestName: "aegis-browser.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "installer\aegis.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; DestName: "LICENZA.txt"; Flags: ignoreversion
Source: "crates\aegis-desktop\lang\MPL-2.0.txt"; DestDir: "{app}\Licenze"; Flags: ignoreversion
Source: "crates\aegis-desktop\lang\OFL.txt"; DestDir: "{app}\Licenze"; Flags: ignoreversion
Source: "crates\aegis-desktop\lang\NOTICE.txt"; DestDir: "{app}\Licenze"; Flags: ignoreversion
Source: "crates\aegis-desktop\lang\source.json"; DestDir: "{app}\Licenze"; Flags: ignoreversion
Source: "vendor\wry\LICENSE-MIT"; DestDir: "{app}\Licenze"; DestName: "Wry-MIT.txt"; Flags: ignoreversion
#ifndef QA
[Icons]
Name: "{userprograms}\AegisBrowser"; Filename: "{app}\aegis-browser.exe"; IconFilename: "{app}\aegis.ico"
Name: "{userdesktop}\AegisBrowser"; Filename: "{app}\aegis-browser.exe"; IconFilename: "{app}\aegis.ico"; Tasks: desktopicon
#endif
[Run]
Filename: "{app}\aegis-browser.exe"; Parameters: "{#RestartArgs}"; Flags: nowait; Check: IsAegisUpdate
#ifndef QA
Filename: "{app}\aegis-browser.exe"; Description: "Avvia AegisBrowser"; Flags: postinstall nowait skipifsilent unchecked
#endif


