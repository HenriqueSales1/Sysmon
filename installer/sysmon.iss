
#ifndef AppVersion
  #define AppVersion "0.1.2"
#endif

[Setup]
AppId={{6B0E7C2A-3D41-4F6B-9A55-2C8E1F7D9B34}
AppName=Sysmon
AppVersion={#AppVersion}
AppPublisher=Henrique Sabino Sales
DefaultDirName={autopf}\Sysmon
DisableProgramGroupPage=yes
PrivilegesRequired=admin
AppMutex=Local\Sysmon.Tray.SingleInstance,Local\Sysmon.Window.InUse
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
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\sysmon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\icons\LICENSE-Lucide.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\fonts\*-OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Sysmon"; Filename: "{app}\sysmon.exe"; Parameters: "--window"; IconFilename: "{app}\sysmon.ico"
Name: "{autodesktop}\Sysmon"; Filename: "{app}\sysmon.exe"; Parameters: "--window"; IconFilename: "{app}\sysmon.ico"; Tasks: desktopicon

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Sysmon"; ValueData: """{app}\sysmon.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\sysmon.exe"; Description: "Iniciar o Sysmon agora"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
; Replace the legacy entry with the same RunOnceId in existing installations.
Filename: "{sys}\cmd.exe"; Parameters: "/D /C exit 0"; Flags: runhidden; RunOnceId: "KillSysmon"
