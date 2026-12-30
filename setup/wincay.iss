; The setup. For one person, without admin rights: everything goes into their own folder for programs.
; ISCC.exe /DVersion=1.2.3 /DFrom=<folder with our programs> /O<where to> setup\wincay.iss

#ifndef Version
  #error Which version? /DVersion=1.2.3
#endif
#ifndef From
  #error Where are the programs? /DFrom=folder
#endif

[Setup]
; The updates look for this number as well, see crates/update/src/lib.rs.
AppId={{9C5A7B0E-5D1C-4E0B-9A53-6D0B2C6E41F7}
AppName=Wincay
AppVersion={#Version}
AppVerName=Wincay {#Version}
AppPublisher=Ryhox
AppPublisherURL=https://github.com/Ryhox/wincay
AppSupportURL=https://github.com/Ryhox/wincay/issues
VersionInfoVersion={#Version}
UninstallDisplayName=Wincay
UninstallDisplayIcon={app}\wincay-settings.exe
PrivilegesRequired=lowest
DefaultDirName={autopf}\Wincay
DisableDirPage=yes
DisableProgramGroupPage=yes
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern dynamic
SetupIconFile=..\crates\stamp\wincay.ico
OutputBaseFilename=Wincay-Setup
Compression=lzma2/max
SolidCompression=yes
; We close our own programs ourselves, and only those of this folder.
CloseApplications=no

[Files]
Source: "{#From}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Wincay"; Filename: "{app}\wincay-settings.exe"

[Run]
Filename: "{app}\wincay-settings.exe"; Description: "Open Wincay"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\wincay-update.exe"; Parameters: "close"; Flags: runhidden; RunOnceId: "close"
; Takes back the autostart and the connection to Claude Code.
Filename: "{app}\wincay-settings.exe"; Parameters: "leave"; Flags: runhidden; RunOnceId: "leave"

[UninstallDelete]
; Updates may have brought files the setup does not know.
Type: filesandordirs; Name: "{app}"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
  Old: String;
begin
  Result := '';
  Old := ExpandConstant('{app}\wincay-update.exe');
  if FileExists(Old) then
    if not Exec(Old, 'close', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
      Result := 'Wincay is still running. Quit it with the icon beside the clock and try again.';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Settings: String;
begin
  Settings := ExpandConstant('{userappdata}\Wincay');
  if (Step = usPostUninstall) and DirExists(Settings) and not UninstallSilent then
    if MsgBox('Delete your settings for Wincay as well?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(Settings, True, True, True);
end;
