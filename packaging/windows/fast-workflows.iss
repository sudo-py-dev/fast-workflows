#ifndef AppVersion
  #error Pass the version with /DAppVersion=x.y.z
#endif
#ifndef BinDir
  #define BinDir "..\..\target\release"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
AppId=io.github.sudo-py-dev.fast-workflows
AppName=Fast Workflows
AppVersion={#AppVersion}
AppPublisher=sudo-py-dev
AppPublisherURL=https://github.com/sudo-py-dev/fast-workflows
AppSupportURL=https://github.com/sudo-py-dev/fast-workflows/issues
AppUpdatesURL=https://github.com/sudo-py-dev/fast-workflows/releases
DefaultDirName={autopf}\Fast Workflows
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\..\LICENSE
UninstallDisplayIcon={app}\fast-workflows.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir={#OutDir}
OutputBaseFilename=fast-workflows-{#AppVersion}-windows-x64-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "he"; MessagesFile: "compiler:Languages\Hebrew.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#BinDir}\fast-workflows.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Fast Workflows"; Filename: "{app}\fast-workflows.exe"
Name: "{autodesktop}\Fast Workflows"; Filename: "{app}\fast-workflows.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\fast-workflows.exe"; Description: "{cm:LaunchProgram,Fast Workflows}"; Flags: nowait postinstall skipifsilent
