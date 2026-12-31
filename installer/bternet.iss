; BterNet Windows Installer Script (Inno Setup 6)

#ifndef AppVersion
  #define AppVersion "0.0.0-beta"
#endif
#ifndef StageDir
  #define StageDir "..\dist"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif
#ifndef IconFile
  #define IconFile "..\assets\icon.ico"
#endif

[Setup]
AppId={{8C7E2E4A-5B6D-4F1A-9A3B-B7E49E700001}
AppName=BterNet
AppVersion={#AppVersion}
AppVerName=BterNet {#AppVersion}
AppPublisher=BterNet
AppPublisherURL=https://github.com/Hajiyor/bternet-client
AppSupportURL=https://github.com/Hajiyor/bternet-client/issues
AppUpdatesURL=https://github.com/Hajiyor/bternet-client/releases
DefaultDirName={autopf}\BterNet
DefaultGroupName=BterNet
AllowNoIcons=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutDir}
OutputBaseFilename=BterNet-{#AppVersion}-Windows-x64-Setup
SetupIconFile={#IconFile}
UninstallDisplayIcon={app}\BterNet.exe
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\BterNet"; Filename: "{app}\BterNet.exe"
Name: "{group}\{cm:UninstallProgram,BterNet}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\BterNet"; Filename: "{app}\BterNet.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\BterNet.exe"; Description: "{cm:LaunchProgram,BterNet}"; Flags: nowait postinstall skipifsilent
