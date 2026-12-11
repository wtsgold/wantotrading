#ifndef Payload
  #error Payload is required
#endif
[Setup]
AppId={code:InstallerIdentity}
UsePreviousLanguage=no
UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousTasks=no
AppName=wantotrading Online
AppVersion={#Version}
VersionInfoVersion={#Version}
AppPublisher=wantotrading
AppPublisherURL=https://github.com/wtsgold/wantotrading
DefaultDirName={code:InstallDirectory}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableDirPage=no
DisableProgramGroupPage=yes
OutputDir={#OutDir}
OutputBaseFilename=wantotrading-online-windows-x64-setup
SetupIconFile={#Payload}\wantotrading.ico
UninstallDisplayIcon={app}\{#LaunchExe}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Payload}\wanto-online.exe"; DestDir: "{app}"; DestName: "{#LaunchExe}"; Flags: ignoreversion
Source: "{#Payload}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\wantotrading.ico"; DestDir: "{app}"; DestName: "{#LaunchIcon}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\client-manifest.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\使用说明.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bootstrapper}"; DestName: "MicrosoftEdgeWebview2Setup.exe"; Flags: dontcopy

[Icons]
Name: "{autoprograms}\wantotrading Online"; Filename: "{app}\{#LaunchExe}"; IconFilename: "{app}\{#LaunchIcon}"; AppUserModelID: "Wantotrading.Online"; Check: not IsQa
Name: "{autodesktop}\wantotrading Online"; Filename: "{app}\{#LaunchExe}"; IconFilename: "{app}\{#LaunchIcon}"; AppUserModelID: "Wantotrading.Online"; Tasks: desktopicon; Check: not IsQa

[Run]
Filename: "{app}\{#LaunchExe}"; Description: "{cm:LaunchProgram,wantotrading}"; Flags: nowait postinstall skipifsilent; Check: not IsQa

[Code]
function IsQa: Boolean;
begin
  Result := ExpandConstant('{param:QA|0}') = '1';
end;

function InstallerIdentity(Param: String): String;
begin
  if IsQa then Result := '{7D941A8C-8DCE-4F60-8292-8334C1B572C1}'
  else Result := '{4F538B2E-11A6-439A-BE17-5AC0175D0900}';
end;

function InstallDirectory(Param: String): String;
var Previous: String;
begin
  Result := ExpandConstant('{localappdata}\Programs\wantotrading-online');
  if IsQa then begin Result := Result + '-qa'; exit; end;
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{4F538B2E-11A6-439A-BE17-5AC0175D0900}_is1', 'InstallLocation', Previous) and (Previous <> '') then Result := Previous;
end;

function HasWebView: Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(HKLM32, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0');
  if not Result then Result := RegQueryStringValue(HKCU32, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if not HasWebView then begin
    ExtractTemporaryFile('MicrosoftEdgeWebview2Setup.exe');
    if not Exec(ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe'), '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, Code) or not HasWebView then
      Result := 'Microsoft WebView2 could not be installed. Connect to the internet and try again.';
  end;
end;
