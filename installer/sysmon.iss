
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{6B0E7C2A-3D41-4F6B-9A55-2C8E1F7D9B34}
AppName=Sysmon
AppVersion={#AppVersion}
AppPublisher=Henrique Sabino Sales
DefaultDirName={autopf}\Sysmon
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=output
OutputBaseFilename=Sysmon-Setup-{#AppVersion}
SetupIconFile=..\assets\sysmon.ico
UninstallDisplayIcon={app}\sysmon.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "autostart"; Description: "Iniciar o Sysmon (bandeja) com o Windows"
Name: "desktopicon"; Description: "Criar um atalho na Área de Trabalho"; Flags: unchecked

[Files]
Source: "..\target\release\sysmon.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\icons\LICENSE-Lucide.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\fonts\*-OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Sysmon"; Filename: "{app}\sysmon.exe"; Parameters: "--window"
Name: "{autodesktop}\Sysmon"; Filename: "{app}\sysmon.exe"; Parameters: "--window"; Tasks: desktopicon

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Sysmon"; ValueData: """{app}\sysmon.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\sysmon.exe"; Description: "Iniciar o Sysmon agora"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM sysmon.exe"; Flags: runhidden; RunOnceId: "KillSysmon"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  rc: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM sysmon.exe', '', SW_HIDE, ewWaitUntilTerminated, rc);
  Result := '';
end;
