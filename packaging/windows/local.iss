; Native chart core. Optional applications and runtimes are installed separately.
#ifndef Payload
  #error Payload is required
#endif
#ifndef Version
  #define Version "0.3.6"
#endif
[Setup]
AppId={code:InstallerIdentity}
UsePreviousLanguage=no
UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousTasks=no
AppName=wantotrading
AppVersion={#Version}
VersionInfoVersion={#Version}
AppPublisher=wantotrading
AppPublisherURL=https://github.com/wtsgold/wantotrading
DefaultDirName={code:InstallDirectory}
DefaultGroupName=wantotrading
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableProgramGroupPage=yes
DisableDirPage=no
OutputDir={#OutDir}
OutputBaseFilename=wantotrading-local-windows-x64-setup
SetupIconFile={#Payload}\opentern.ico
UninstallDisplayIcon={app}\{#LaunchExe}
UninstallDisplayName=wantotrading
WizardStyle=modern
Compression=lzma2/max
LZMANumBlockThreads=4
LZMADictionarySize=64
SolidCompression=yes
DiskSpanning=no
CloseApplications=yes
RestartApplications=no
SetupLogging=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Payload}\opentern.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\opentern.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\manifest.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\local-edition.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\使用说明.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\opentern.exe"; DestDir: "{app}"; DestName: "{#LaunchExe}"; Flags: ignoreversion
Source: "{#Payload}\opentern.ico"; DestDir: "{app}"; DestName: "{#LaunchIcon}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\wantotrading"; Filename: "{app}\{#LaunchExe}"; IconFilename: "{app}\{#LaunchIcon}"; AppUserModelID: "Opentern.Desktop"; Check: not IsQa
Name: "{autodesktop}\wantotrading"; Filename: "{app}\{#LaunchExe}"; IconFilename: "{app}\{#LaunchIcon}"; AppUserModelID: "Opentern.Desktop"; Tasks: desktopicon; Check: not IsQa

[Run]
Filename: "{app}\{#LaunchExe}"; Description: "{cm:LaunchProgram,wantotrading}"; Flags: nowait postinstall skipifsilent; Check: not IsQa

[Code]
function IsQa: Boolean;
begin
  Result := ExpandConstant('{param:QA|0}') = '1';
end;

function InstallerIdentity(Param: String): String;
begin
  if IsQa then
    Result := '{1A878B23-02C1-49DF-905F-62524BDB6F24}'
  else
    Result := '{6B43380A-7DA8-43A5-98A1-57609724C945}';
end;

function InstallDirectory(Param: String): String;
var
  Previous: String;
begin
  Result := ExpandConstant('{localappdata}\Programs\wantotrading');
  if IsQa then begin
    Result := ExpandConstant('{localappdata}\Programs\wantotrading-local-installer-qa');
    exit;
  end;
  if RegQueryStringValue(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6B43380A-7DA8-43A5-98A1-57609724C945}_is1',
    'InstallLocation', Previous) and (Previous <> '') then
    Result := Previous;
end;
