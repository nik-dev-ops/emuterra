# Install and uninstall the Windows installer to verify it; used by ci/verify-release.sh.

param(
    [Parameter(Mandatory = $true)][string]$Setup
)

$ErrorActionPreference = 'Stop'

$local = Join-Path $env:TEMP ('emuterra-setup-' + [guid]::NewGuid().ToString('N') + '.exe')
Copy-Item -Force $Setup $local

$base = Join-Path $env:TEMP ('emuterra-nsis-' + [guid]::NewGuid().ToString('N'))
$target = Join-Path $base 'app'
$profileDir = Join-Path $base 'home'
New-Item -ItemType Directory -Force $target, $profileDir, "$profileDir\AppData\Roaming", "$profileDir\AppData\Local" | Out-Null

$env:USERPROFILE = $profileDir
$env:APPDATA = "$profileDir\AppData\Roaming"
$env:LOCALAPPDATA = "$profileDir\AppData\Local"

$p = Start-Process -Wait -PassThru -FilePath $local -ArgumentList '/S', "/D=$target"
Write-Output "install_exit=$($p.ExitCode)"
if ($p.ExitCode -ne 0) { exit 1 }
if (-not (Test-Path "$target\emt.exe")) { Write-Output 'no_exe'; exit 1 }

$version = & "$target\emt.exe" --version
Write-Output "version=$version"

New-Item -ItemType Directory -Force "$env:APPDATA\emuterra" | Out-Null
Set-Content "$env:APPDATA\emuterra\keep-me.txt" 'the data an uninstall must keep'

$u = Start-Process -Wait -PassThru -FilePath "$target\uninstall.exe" -ArgumentList '/S'
Write-Output "uninstall_exit=$($u.ExitCode)"
Write-Output "removed=$(-not (Test-Path $target))"
Write-Output "kept=$(Test-Path "$env:APPDATA\emuterra\keep-me.txt")"

Remove-Item -Recurse -Force $base, $local -ErrorAction SilentlyContinue
