; The installer. Build it with installer\build.ps1, which passes Version and Program.

[Setup]
; Never change it: it ties updates and uninstalling to the installed copy.
AppId={{5B0E5B0C-3B63-4C0F-9B0E-6E1C0A7D2F41}
AppName=Paddock
AppVersion={#Version}
AppVerName=Paddock {#Version}
AppPublisher=pchaikalis
AppPublisherURL=https://github.com/pchaikalis/Paddock
AppSupportURL=https://github.com/pchaikalis/Paddock/issues
AppUpdatesURL=https://github.com/pchaikalis/Paddock/releases
VersionInfoVersion={#Version}
; For the current user only, so no administrator rights.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Paddock
DisableProgramGroupPage=yes
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=paddock.ico
UninstallDisplayIcon={app}\paddock.exe
UninstallDisplayName=Paddock
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=Paddock-Setup-{#Version}
RestartApplications=no

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "paddock.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Paddock"; Filename: "{app}\paddock.exe"

[Run]
Filename: "{app}\paddock.exe"; Description: "{cm:LaunchProgram,Paddock}"; Flags: nowait postinstall skipifsilent

[Code]
function RunPaddock(Exe, Arguments: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(Exe, Arguments, '', SW_SHOWNORMAL, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ Closes a running Paddock as its Exit does, so that desktop items return first. The new program
  does it, because an older one may not know how. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('paddock.exe');
  if not RunPaddock(ExpandConstant('{tmp}\paddock.exe'), '--close') then
    Result := 'Paddock is still running. Choose Exit in the menu of its tray icon, then try again.';
end;

{ Before any file is deleted: items return to the desktop. If one cannot, nothing is removed. }
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Arguments, Exe: String;
begin
  if Step <> usUninstall then
    exit;
  Exe := ExpandConstant('{app}\paddock.exe');
  if not FileExists(Exe) then
    exit;
  Arguments := '--uninstall';
  if SuppressibleMsgBox('Delete your fences and settings too?' + #13#10#13#10 +
      'Your files are not deleted. Choose No if you may install Paddock again.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
    Arguments := Arguments + ' --forget';
  if not RunPaddock(Exe, Arguments) then
    Abort;
end;
