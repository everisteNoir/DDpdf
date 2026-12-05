#ifndef AppVersion
  #define AppVersion "1.3.0"
#endif

#ifndef PackageDir
  #define PackageDir "dist\DDpdf-" + AppVersion + "-windows-x64-portable"
#endif

[Setup]
AppId={{9F1C0D81-35F2-4B72-A1F4-73A02A6C8120}
AppName=DDpdf
AppVersion={#AppVersion}
AppVerName=DDpdf {#AppVersion}
AppPublisher=DDpdf contributors
DefaultDirName={autopf}\DDpdf
DefaultGroupName=DDpdf
UninstallDisplayIcon={app}\ddpdf.exe

ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin

OutputDir=dist\installer
OutputBaseFilename=DDpdf-Setup-{#AppVersion}-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

; Add SetupIconFile when a dedicated .ico asset is committed to the repository.
; SetupIconFile=assets\ddpdf.ico

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "{#PackageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\DDpdf"; Filename: "{app}\ddpdf.exe"
Name: "{autodesktop}\DDpdf"; Filename: "{app}\ddpdf.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\ddpdf.exe"; Description: "Launch DDpdf"; Flags: postinstall nowait skipifsilent

; Deliberately do not delete %APPDATA%\DarkDragon\DDpdf during uninstall.
; User preferences and reading-session data must survive application removal.
