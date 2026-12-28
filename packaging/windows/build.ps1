$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
$root = (Get-Location).Path
$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
switch ($arch) {
  'Arm64' { $label = 'arm64'; $allowed = 'arm64'; $machine = 0xaa64 }
  'X64' { $label = 'x64'; $allowed = 'x64compatible'; $machine = 0x8664 }
  default { throw "Unsupported architecture $arch" }
}
$payload = Join-Path $root 'target\windows-payload'
$out = Join-Path $root 'target\packages'
New-Item -Type Directory -Force $payload,$out | Out-Null
cargo build --locked --release -p cellweave-desktop --features native
if ($LASTEXITCODE -ne 0) { throw 'Native build failed' }
Copy-Item target\release\cellweave.exe,LICENSE $payload -Force
python scripts/third-party.py (Join-Path $payload 'third-party')
if ($LASTEXITCODE -ne 0) { throw 'Licensing inventory failed' }
$bytes = [System.IO.File]::ReadAllBytes((Join-Path $payload 'cellweave.exe'))
$pe = [BitConverter]::ToInt32($bytes,0x3c)
if ([BitConverter]::ToUInt16($bytes,$pe+4) -ne $machine) { throw "Wrong PE architecture" }
$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (!$iscc) { $iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe' }
if (!(Test-Path $iscc)) { throw 'Expected Inno Setup 6 on runner' }
& $iscc "/DTargetArch=$allowed" "/DTargetLabel=$label" "/DOutputDir=$out" "/DPayload=$payload" packaging/windows/cellweave.iss
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed' }
$exe = Join-Path $out "Cellweave-windows-$label-setup.exe"
# Install/uninstall on the disposable CI worker only, never on the owner's machine.
if ($env:CI -eq 'true') {
  $dir = Join-Path $root 'target\installer-smoke'
  if (Test-Path $dir) { throw 'Smoke install directory already exists' }
  $p = Start-Process -FilePath $exe -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$dir`"" -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "Installer failed: $($p.ExitCode)" }
  $p = Start-Process -FilePath (Join-Path $dir 'cellweave.exe') -ArgumentList '--smoke-test' -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "Installed smoke failed: $($p.ExitCode)" }
  $p = Start-Process -FilePath (Join-Path $dir 'unins000.exe') -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw 'Uninstaller failed' }
}
$hash = (Get-FileHash -Algorithm SHA256 $exe).Hash.ToLowerInvariant()
"$hash  $(Split-Path $exe -Leaf)" | Set-Content -Encoding ascii "$exe.sha256"
