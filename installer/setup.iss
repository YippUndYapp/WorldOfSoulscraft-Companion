; Setup der Begleit-App (Inno Setup 6.7). Aufruf, nachdem die App gebaut ist:
;   iscc /DExe=..\target\release\WorldOfSoulscraft-Companion.exe installer\setup.iss

#ifndef Exe
  #define Exe "..\target\release\WorldOfSoulscraft-Companion.exe"
#endif
#define AppName "World of Soulscraft Companion"
#define AppExe "WorldOfSoulscraft-Companion.exe"
#define AppVersion GetStringFileInfo(Exe, "ProductVersion")
; dieselben Namen wie in src/desktop.rs
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
#define RunName "SoulscraftCompanion"

[Setup]
AppId={{EEB915F0-D99F-4CD6-84F8-C78BF8DA7AC6}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Yipp und Yapp
AppPublisherURL=https://github.com/YippUndYapp/WorldOfSoulscraft-Companion
VersionInfoVersion={#AppVersion}
; nur für den eigenen Benutzer, ohne Administratorrechte
PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DefaultDirName={autopf}\World of Soulscraft Companion
DisableWelcomePage=no
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=WorldOfSoulscraft-Companion-Setup
SetupIconFile=..\assets\logo.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern dynamic windows11
WizardImageFile=panel.png
WizardSmallImageFile=logo.png
WizardImageFileDynamicDark=panel.png
WizardSmallImageFileDynamicDark=logo.png
Compression=lzma2/max
SolidCompression=yes
; Sprache von Windows, sonst Englisch
ShowLanguageDialog=no
LanguageDetectionMethod=uilanguage

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "zh"; MessagesFile: "languages\ChineseSimplified.isl"
Name: "tw"; MessagesFile: "languages\ChineseTraditional.isl"

[CustomMessages]
en.Autostart=Start with Windows (in the notification area)
de.Autostart=Mit Windows starten (im Infobereich)
fr.Autostart=Démarrer avec Windows (zone de notification)
es.Autostart=Iniciar con Windows (en el área de notificación)
it.Autostart=Avvia con Windows (nell'area di notifica)
pt.Autostart=Iniciar com o Windows (na área de notificação)
ru.Autostart=Запускать вместе с Windows (в области уведомлений)
ko.Autostart=Windows와 함께 시작 (알림 영역)
zh.Autostart=随 Windows 启动（在通知区域）
tw.Autostart=隨 Windows 啟動（在通知區域）
en.StillRunning=The Companion App is still running. Right-click its icon next to the clock, choose "Quit" and try again.
de.StillRunning=Die Begleit-App läuft noch. Klicke mit der rechten Maustaste auf ihr Symbol neben der Uhr, wähle „Beenden“ und versuche es noch einmal.
fr.StillRunning=L'application compagnon est encore ouverte. Fais un clic droit sur son icône près de l'horloge, choisis « Quitter » et réessaie.
es.StillRunning=La aplicación complementaria sigue abierta. Haz clic derecho en su icono junto al reloj, elige "Salir" e inténtalo de nuevo.
it.StillRunning=L'app di accompagnamento è ancora aperta. Fai clic destro sulla sua icona accanto all'orologio, scegli "Esci" e riprova.
pt.StillRunning=O aplicativo complementar ainda está aberto. Clique com o botão direito no ícone ao lado do relógio, escolha "Sair" e tente de novo.
ru.StillRunning=Приложение-компаньон ещё работает. Щёлкни правой кнопкой по его значку рядом с часами, выбери «Выход» и попробуй снова.
ko.StillRunning=보조 앱이 아직 실행 중입니다. 시계 옆의 아이콘을 마우스 오른쪽 버튼으로 클릭하고 "종료"을(를) 선택한 뒤 다시 시도하세요.
zh.StillRunning=配套应用仍在运行。请右键点击时钟旁的图标，选择“退出”，然后重试。
tw.StillRunning=配套應用程式仍在執行。請在時鐘旁的圖示上按右鍵，選擇「結束」，然後再試一次。
en.Kept=Your settings and save backups are still on this PC. You can find them here:
de.Kept=Deine Einstellungen und die Sicherungen deiner Spielstände sind noch auf diesem PC. Du findest sie hier:
fr.Kept=Tes réglages et les copies de tes sauvegardes sont toujours sur ce PC. Tu les trouveras ici :
es.Kept=Tus ajustes y las copias de tus partidas siguen en este PC. Los encontrarás aquí:
it.Kept=Le tue impostazioni e le copie dei tuoi salvataggi sono ancora su questo PC. Le trovi qui:
pt.Kept=Suas configurações e as cópias dos seus jogos salvos continuam neste PC. Elas estão aqui:
ru.Kept=Твои настройки и копии сохранений остались на этом компьютере. Они лежат здесь:
ko.Kept=설정과 저장 데이터 백업은 이 PC에 그대로 남아 있습니다. 위치:
zh.Kept=你的设置和存档备份仍保留在这台电脑上，位置如下：
tw.Kept=你的設定和存檔備份仍保留在這台電腦上，位置如下：

[Tasks]
Name: "autostart"; Description: "{cm:Autostart}"; Flags: unchecked; Check: FirstTime
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "YippUndYapp.Soulscraft.Companion"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "YippUndYapp.Soulscraft.Companion"; Tasks: desktopicon

[Registry]
; Autostart (auch der in der App eingeschaltete) verschwindet beim Deinstallieren
Root: HKCU; Subkey: "{#RunKey}"; ValueType: none; ValueName: "{#RunName}"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
var
  Installed: String;

{ Aufruf aus der App: /update=1 /relaunch=<Startparameter>. Muss so bleiben, ältere Fassungen rufen es auf. }
function Updating: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

function HasAutostart: Boolean;
begin
  Result := RegValueExists(HKCU, '{#RunKey}', '{#RunName}');
end;

{ Bei einem Update gilt, was in der App eingestellt ist. }
function FirstTime: Boolean;
begin
  Result := not HasAutostart and not FileExists(ExpandConstant('{app}\{#AppExe}'));
end;

function QuitApp(Exe: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ Eine laufende App beenden, damit ihre Datei ersetzt werden kann. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Installed := ExpandConstant('{app}\{#AppExe}');
  ExtractTemporaryFile('{#AppExe}');
  if not QuitApp(ExpandConstant('{tmp}\{#AppExe}')) then
    Result := CustomMessage('StillRunning');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  { Ein vorhandener Eintrag kann auf eine andere Kopie der App zeigen. Form wie in src/desktop.rs. }
  if (CurStep = ssPostInstall) and (HasAutostart or WizardIsTaskSelected('autostart')) then
    RegWriteStringValue(HKCU, '{#RunKey}', '{#RunName}', ExpandConstant('"{app}\{#AppExe}" --tray'));
end;

{ Nach einem Update aus der App läuft sie weiter, auch wenn das Setup gescheitert ist. }
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if Updating and (Installed <> '') then
    Exec(Installed, ExpandConstant('{param:relaunch|}'), ExtractFileDir(Installed), SW_SHOWNORMAL, ewNoWait, Code);
end;

function InitializeUninstall: Boolean;
var
  Exe: String;
begin
  Exe := ExpandConstant('{app}\{#AppExe}');
  Result := not FileExists(Exe) or QuitApp(Exe);
  if not Result then
    SuppressibleMsgBox(CustomMessage('StillRunning'), mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent and DirExists(ExpandConstant('{localappdata}\SoulscraftApp')) then
    MsgBox(CustomMessage('Kept') + #13#10#13#10 + ExpandConstant('{userappdata}\SoulscraftApp') + #13#10 + ExpandConstant('{localappdata}\SoulscraftApp'), mbInformation, MB_OK);
end;
