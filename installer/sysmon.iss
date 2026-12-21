#ifndef AppVersion
  #define AppVersion "0.2.0"
#endif
#ifndef AppBinary
  #error AppBinary deve apontar para a build Tauri de distribuicao.
#endif
#ifndef WebViewBootstrapper
  #error WebViewBootstrapper deve apontar para o bootstrapper Microsoft validado.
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
CloseApplications=no
RestartApplications=no
UsePreviousTasks=yes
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
Source: "{#AppBinary}"; DestDir: "{app}"; DestName: "sysmon.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\sysmon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\icons\LICENSE-Lucide.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\fonts\*-OFL.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#WebViewBootstrapper}"; Flags: dontcopy noencryption

[Icons]
Name: "{autoprograms}\Sysmon"; Filename: "{app}\sysmon.exe"; Parameters: "--window"; IconFilename: "{app}\sysmon.ico"
Name: "{autodesktop}\Sysmon"; Filename: "{app}\sysmon.exe"; Parameters: "--window"; IconFilename: "{app}\sysmon.ico"; Tasks: desktopicon

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Sysmon"; ValueData: """{app}\sysmon.exe"" --tray"; Flags: uninsdeletevalue; Tasks: autostart
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Sysmon"; Flags: deletevalue; Check: not WizardIsTaskSelected('autostart')

[Run]
Filename: "{app}\sysmon.exe"; Parameters: "--window"; Description: "Iniciar o Sysmon agora"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
; Replace the legacy entry with the same RunOnceId in existing installations.
Filename: "{sys}\cmd.exe"; Parameters: "/D /C exit 0"; Flags: runhidden; RunOnceId: "KillSysmon"

[Code]
const
  RuntimeKey = 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  SysmonMutexes = 'Local\Sysmon.Tray.SingleInstance,Local\Sysmon.Window.InUse';

function RuntimeInstalled: Boolean;
var
  Version: String;
  Packed: Int64;
begin
  Result := False;
  { The application is installed for all users, so require the machine runtime. }
  if RegQueryStringValue(HKLM32, RuntimeKey, 'pv', Version) then
    if StrToVersion(Version, Packed) then
      Result := Packed > 0;
  if Result then
    Log('WebView2 Runtime encontrado: ' + Version);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if CheckForMutexes(SysmonMutexes) then
  begin
    Result := 'Feche o Sysmon pela bandeja e execute o instalador novamente.';
    Exit;
  end;

  if not RuntimeInstalled then
  begin
    Log('WebView2 Runtime ausente. Instalando pelo bootstrapper Microsoft.');
    WizardForm.PreparingLabel.Caption := 'Instalando o Microsoft Edge WebView2 Runtime. Aguarde...';
    try
      ExtractTemporaryFile('MicrosoftEdgeWebview2Setup.exe');
      if not Exec(ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe'),
        '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, Code) then
        RaiseException('Falha ao iniciar o bootstrapper (código ' + IntToStr(Code) + ').');
      Log('WebView2 bootstrapper: código ' + IntToStr(Code));
      if not RuntimeInstalled then
        RaiseException('O WebView2 não foi detectado após a instalação (código ' + IntToStr(Code) + ').');
    except
      Result := GetExceptionMessage + #13#10 +
        'Verifique sua conexão com a internet ou instale o WebView2 Runtime Evergreen em https://developer.microsoft.com/microsoft-edge/webview2/ e execute o instalador do Sysmon novamente.';
      Log(Result);
      Exit;
    end;
  end;

  if CheckForMutexes(SysmonMutexes) then
    Result := 'Feche o Sysmon pela bandeja e execute o instalador novamente.';
end;
