; BterNet Windows Installer Script (Inno Setup 6)

#ifndef AppVersion
  #define AppVersion "0.0.1-beta"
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
#ifndef FarsiIsl
  #define FarsiIsl "Farsi.isl"
#endif

[Setup]
AppId={{8C7E2E4A-5B6D-4F1A-9A3B-B7E49E700001}
AppName=BterNet
AppVersion={#AppVersion}
AppVerName=BterNet {#AppVersion}
AppPublisher=BterNet
AppPublisherURL=https://github.com/Hajiyor/bternet
AppSupportURL=https://github.com/Hajiyor/bternet/issues
AppUpdatesURL=https://github.com/Hajiyor/bternet/releases
DefaultDirName={autopf}\BterNet
DefaultGroupName=BterNet
AllowNoIcons=yes
PrivilegesRequired=admin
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
Name: "farsi"; MessagesFile: "{#FarsiIsl}"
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
Filename: "{app}\BterNet.exe"; Description: "{cm:LaunchProgram,BterNet}"; Flags: nowait postinstall skipifsilent shellexec

[UninstallDelete]
Type: filesandordirs; Name: "{app}"

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: string;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    { Always remove Windows autostart entry if present }
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'BterNet');
    RegDeleteValue(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Run', 'BterNet');

    { Optionally remove all user configs, settings, and managed cores }
    DataDir := ExpandConstant('{userappdata}\BterNet');
    if DirExists(DataDir) and (not UninstallSilent) then
    begin
      if MsgBox(
        'Do you also want to completely remove your saved BterNet configs, settings, and downloaded cores?' + #13#10 + DataDir,
        mbConfirmation,
        MB_YESNO or MB_DEFBUTTON2
      ) = IDYES then
      begin
        DelTree(DataDir, True, True, True);
      end;
    end;
  end;
end;
