; Cosmos 7.1 — Windows installer (Inno Setup 6).
; Build: run scripts/build-windows.sh (or cargo build --release on Windows), then
;        iscc installer\cosmos.iss
;
; What this installer does:
;   * copies cosmos.exe, cosmos-cli.exe, documentation and licences to Program Files
;     (or the user's local programs folder when installed without admin rights)
;   * backs up any existing Cosmos configuration (%APPDATA%\CosmosAudio) before installing
;   * creates Start-menu (and optional desktop) shortcuts; Cosmos itself adds a per-user
;     log-on entry (Settings > Start with Windows), removed again on uninstall
; What it never does:
;   * install, replace or modify any driver (the RedGear / C-Media driver is left untouched)
;   * change Windows audio settings
; Uninstall removes the program; settings and profiles are kept unless the user ticks the
; removal option (a backup is made first in any case).

#define AppName "Cosmos 7.1"
#define AppVersion "0.1.0"
#define AppExe "cosmos.exe"
; Cross-build output by default; a native Windows build passes /DBinDir=..\target\release
#ifndef BinDir
  #define BinDir "..\target\x86_64-pc-windows-gnu\release"
#endif

[Setup]
AppId={{6C1C1E4B-7E5B-4E8C-9C0B-3B0A5F2C7A71}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Cosmos 7.1 contributors
DefaultDirName={autopf}\Cosmos
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\out
OutputBaseFilename=Cosmos-7.1-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\crates\cosmos-app\icons\cosmos.ico
LicenseFile=..\LICENSE-MIT
UninstallDisplayIcon={app}\{#AppExe}
CloseApplications=no

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#BinDir}\cosmos.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\cosmos-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\scripts\make-kit.ps1"; DestDir: "{app}\scripts"; Flags: ignoreversion
Source: "..\scripts\kit\*"; DestDir: "{app}\scripts\kit"; Flags: ignoreversion
Source: "..\docs\results\*.md"; DestDir: "{app}\docs\results"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\assets\hrtf\README.md"; DestDir: "{app}\licenses"; DestName: "MIT-KEMAR-HRTF.md"; Flags: ignoreversion

[InstallDelete]
; older versions put the shortcuts in a "Cosmos 7.1" Start-menu folder
Type: filesandordirs; Name: "{autoprograms}\{#AppName}"

[Icons]
; top-level entry: shows directly in Start > All apps and in Start search (uninstall via Settings > Apps)
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Comment: "7.1 virtual surround for your headset"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; Cosmos adds this log-on entry itself (Settings > Start with Windows); remove it on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "Cosmos 7.1"; ValueType: none; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent
; silent installs and updates: start in the background (tray) so sound keeps working
Filename: "{app}\{#AppExe}"; Parameters: "--background"; Flags: nowait runasoriginaluser; Check: WizardSilent

[Code]
function ConfigDir(): String;
begin
  Result := ExpandConstant('{userappdata}\CosmosAudio');
end;

{ Copy %APPDATA%\CosmosAudio to %APPDATA%\CosmosAudio-backup-YYYYMMDD-HHMMSS (xcopy keeps the tree). }
procedure BackupConfig(Reason: String);
var
  Dest: String;
  Code: Integer;
begin
  if DirExists(ConfigDir()) then
  begin
    Dest := ConfigDir() + '-backup-' + GetDateTimeString('yyyymmdd-hhnnss', #0, #0);
    Exec(ExpandConstant('{sys}\xcopy.exe'), '"' + ConfigDir() + '" "' + Dest + '\" /E /I /Q /Y', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Log(Format('%s: configuration backed up to %s (xcopy exit %d)', [Reason, Dest, Code]));
  end;
end;

{ Cosmos hides to the tray when asked to close, so the Restart Manager cannot close it.
  End it directly before files are replaced (settings and profiles are already saved). }
procedure StopCosmos();
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM cosmos.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopCosmos();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopCosmos();
  Result := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    BackupConfig('install');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    BackupConfig('uninstall');
    if DirExists(ConfigDir()) then
      if MsgBox('Also delete your Cosmos settings and profiles?' + #13#10 +
                '(A backup was just saved next to them in %APPDATA%.)',
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(ConfigDir(), True, True, True);
  end;
end;
