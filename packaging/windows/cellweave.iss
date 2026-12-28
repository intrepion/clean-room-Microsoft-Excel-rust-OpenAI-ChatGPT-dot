#define AppName "Cellweave"
#define AppVersion "0.1.0"
[Setup]
AppId={{B4E3A707-FE75-4BFA-B7A7-B83C75EE3EBB}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Intrepion
DefaultDirName={localappdata}\Programs\Cellweave
DefaultGroupName=Cellweave
PrivilegesRequired=lowest
ArchitecturesAllowed={#TargetArch}
ArchitecturesInstallIn64BitMode={#TargetArch}
OutputDir={#OutputDir}
OutputBaseFilename=Cellweave-windows-{#TargetLabel}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\cellweave.exe
[Files]
Source: "{#Payload}\cellweave.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\third-party\*"; DestDir: "{app}\third-party"; Flags: ignoreversion recursesubdirs createallsubdirs
[Icons]
Name: "{group}\Cellweave"; Filename: "{app}\cellweave.exe"
