; DDpdf 0.3.2 - Windows x64 installer
; Requires Inno Setup 6.3 or newer.
; Build from the repository root after scripts/package-portable.ps1 succeeds.

#define AppName "DDpdf"
#define AppVersion "0.3.2"
#define AppPublisher "EveristeNoir"
#define AppExeName "ddpdf.exe"
#define PortableDir "dist\DDpdf-0.3.2-windows-x64-portable"

[Setup]
; Keep this AppId unchanged for all future DDpdf upgrades.
AppId={{8F76F606-9AD2-4E05-AA7E-DD95E4BA43E}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion} (Windows x64)
AppPublisher={#AppPublisher}
AppPublisherURL=https://github.com/everisteNoir/DDpdf
AppSupportURL=https://github.com/everisteNoir/DDpdf/issues
AppUpdatesURL=https://github.com/everisteNoir/DDpdf/releases

DefaultDirName={autopf}\DDpdf
DefaultGroupName=DDpdf
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#AppExeName}

ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin

LicenseFile=LICENSE

OutputDir=dist\installer
OutputBaseFilename=DDpdf-Setup-{#AppVersion}-x64

Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupLogging=yes

VersionInfoVersion=0.3.2.0
VersionInfoCompany={#AppPublisher}
VersionInfoDescription=DDpdf Windows x64 Setup
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}

SetupIconFile=assets\ddpdf.ico

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
; Package the already-tested portable directory, including pdfium.dll,
; bundled assets, and third-party notices/licenses.
Source: "{#PortableDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\DDpdf"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"; WorkingDir: "{app}"
Name: "{autodesktop}\DDpdf"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "Launch DDpdf"; Flags: postinstall nowait skipifsilent

; Intentionally no [UninstallDelete] entry:
; DDpdf settings are stored outside {app}, under the user's RoamingAppData
; directory (DarkDragon\DDpdf\config), and must be preserved on uninstall.
