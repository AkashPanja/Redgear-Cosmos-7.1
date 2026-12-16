; Cosmos 7.1 — Windows installer (Inno Setup 6).
; Build: run scripts/build-windows.sh (or cargo build --release on Windows), then
;        iscc installer\cosmos.iss
;
; What this installer does:
;   * copies cosmos.exe, cosmos-cli.exe, documentation and licences to Program Files
;     (or the user's local programs folder when installed without admin rights)
;   * backs up any existing Cosmos configuration (%APPDATA%\CosmosAudio) before installing
;   * creates Start-menu (and optional desktop / log-on) shortcuts
; What it never does:
;   * install, replace or modify any driver (the RedGear / C-Media driver is left untouched)
;   * change Windows audio settings
; Uninstall removes the program; settings and profiles are kept unless the user ticks the
; removal option (a backup is made first in any case).

#define AppName "Cosmos 7.1"
#define AppVersion "0.1.0"
#define AppExe "cosmos.exe"
#define BinDir "..\target\x86_64-pc-windows-gnu\release"

[Setup]
AppId={{6C1C1E4B-7E5B-4E8C-9C0B-3B0A5F2C7A71}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Cosmos 7.1 contributors
DefaultDirName={autopf}\Cosmos
DefaultGroupName={#AppName}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\out
OutputBaseFilename=Cosmos-7.1-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\LICENSE-MIT
UninstallDisplayIcon={app}\{#AppExe}
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "autostart"; Description: "Start Cosmos when I log on"; Flags: unchecked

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
Source: "..\third_party\libmysofa\LICENSE"; DestDir: "{app}\licenses"; DestName: "libmysofa-LICENSE.txt"; Flags: ignoreversion
Source: "..\assets\hrtf\README.md"; DestDir: "{app}\licenses"; DestName: "MIT-KEMAR-HRTF.md"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\Documentation"; Filename: "{app}\docs"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon
Name: "{userstartup}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: autostart

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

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
