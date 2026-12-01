; Windows installer for Dbnova (Inno Setup 6).
; Build it with build-installer.ps1 in the app folder; the result goes to dist\.
; Saved as UTF-8 with BOM, so Inno Setup reads the accented letters of [Messages] correctly.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#define AppName "Dbnova"
#define AppExe "dbnova.exe"

[Setup]
AppId={{8C1E5B7A-3F2D-4C6B-9A41-2D7E5F0B9C11}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppName}
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Installazione di {#AppName}
; installs for the current user without administrator rights; the person can choose "all users"
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
SetupIconFile=app.ico
OutputDir=..\dist
OutputBaseFilename={#AppName}-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

; last page: Dbnova looks for updates on github.com at every start (Preferenze > Generale turns it off)
[Messages]
italian.FinishedLabel=Installazione di [name] completata.%n%nL'applicazione può essere eseguita selezionando le relative icone.%n%nAll'avvio Dbnova controlla su github.com se c'è una versione nuova: puoi disattivarlo in Preferenze > Generale.
italian.FinishedLabelNoIcons=Installazione di [name] completata.%n%nAll'avvio Dbnova controlla su github.com se c'è una versione nuova: puoi disattivarlo in Preferenze > Generale.
english.FinishedLabel=Setup has finished installing [name] on your computer. The application may be launched by selecting the installed shortcuts.%n%nAt every start Dbnova checks github.com for a new version: you can turn this off in Preferenze > Generale.
english.FinishedLabelNoIcons=Setup has finished installing [name] on your computer.%n%nAt every start Dbnova checks github.com for a new version: you can turn this off in Preferenze > Generale.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "app.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; after an automatic (silent) update from inside the program, reopen it
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: WizardSilent

; Connections, saved scripts and the sample database live in %APPDATA%\dbnova and are kept on
; uninstall, so reinstalling or updating never loses them.
