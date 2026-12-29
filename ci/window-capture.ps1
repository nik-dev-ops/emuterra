# Capture window pictures on a private desktop; used by the emuterra-ui tests.

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$BinaryPath,
    [Parameter(Mandatory = $true)][string]$RunDirectory
)

$ErrorActionPreference = 'Stop'
$BinaryPath = [IO.Path]::GetFullPath($BinaryPath)
$RunDirectory = [IO.Path]::GetFullPath($RunDirectory)
if (-not (Test-Path -LiteralPath $BinaryPath -PathType Leaf)) { throw "GUI binary not found: $BinaryPath" }
[void](New-Item -ItemType Directory -Path $RunDirectory -Force)

$portable = Join-Path $RunDirectory 'portable'
[void](New-Item -ItemType Directory -Path $portable -Force)
$portableExe = Join-Path $portable 'emuterra-gui.exe'
Copy-Item -LiteralPath $BinaryPath -Destination $portableExe -Force
[IO.File]::WriteAllText((Join-Path $portable 'portable.flag'), '', [Text.UTF8Encoding]::new($false))

$oldEnv = @{}
foreach ($name in @('USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'HOME', 'HOMEDRIVE', 'HOMEPATH', 'TEMP', 'TMP')) {
    $oldEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
$profile = Join-Path ([IO.Path]::GetTempPath()) ("emuterra-window-capture-" + [guid]::NewGuid().ToString('N'))
if (Test-Path -LiteralPath $profile) { throw "throwaway profile already exists: $profile" }
[void](New-Item -ItemType Directory -Path $profile)
$env:USERPROFILE = $profile
$env:APPDATA = Join-Path $profile 'Roaming'
$env:LOCALAPPDATA = Join-Path $profile 'Local'
$env:HOME = $profile
$env:HOMEDRIVE = [IO.Path]::GetPathRoot($profile).TrimEnd('\')
$env:HOMEPATH = $profile.Substring($env:HOMEDRIVE.Length)
$env:TEMP = $profile
$env:TMP = $profile

try {
    $driver = Join-Path $PSScriptRoot 'win-virtual-input.ps1'

    foreach ($size in @(@{ Width = 1200; Height = 800 }, @{ Width = 1920; Height = 1080 })) {
        $tag = "$($size.Width)x$($size.Height)"
        $work = Join-Path $RunDirectory $tag
        $marker = Join-Path $work '.window-capture-fixture'
        if (Test-Path -LiteralPath $work) {
            if (-not (Test-Path -LiteralPath $marker -PathType Leaf)) {
                throw "refusing to replace unowned capture directory: $work"
            }
            Remove-Item -LiteralPath $work -Recurse -Force
        }
        [void](New-Item -ItemType Directory -Path $work -Force)
        [IO.File]::WriteAllText((Join-Path $work '.window-capture-fixture'), 'owned by window-capture.ps1')
        $data = Join-Path $work 'capture'
        [void](New-Item -ItemType Directory -Path $data -Force)

        $bookmarks = @'
schema = 1

[[bookmark]]
name = "Demo node"
hostname = "192.0.2.44"
port = 22
user = "demo"
group = "Demo hosts/Edge"
auth = { mode = "password", remember = false }
legacy_algorithms = false
note = ""
tags = []
tunnels = []
'@
        [IO.File]::WriteAllText((Join-Path $data 'bookmarks.toml'), $bookmarks, [Text.UTF8Encoding]::new($false))
        [IO.File]::WriteAllText((Join-Path $data 'settings.toml'), "[ui]`nsidebar_width = 204`nside_tab_width = 0`nhome_tab = false`n", [Text.UTF8Encoding]::new($false))

        $driverOutput = & $driver -BinaryPath $portableExe -RunDirectory $work -TargetKind 'tree' -TargetName 'Serial' `
            -CaptureWindow -ResizeWidth $size.Width -ResizeHeight $size.Height -TimeoutSec 45 2>&1
        $driverText = ($driverOutput | Out-String)
        if ($driverText -notmatch 'result=PASS' -or
            $driverText -notmatch 'test_process_stopped=True' -or
            $driverText -notmatch 'private_desktop_closed=True') {
            throw "capture failed for $tag`:`n$driverText"
        }
        $source = Join-Path $work '01-target-after.png'
        $target = Join-Path $RunDirectory "native-$tag.png"
        if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "capture image missing for $tag" }
        Copy-Item -LiteralPath $source -Destination $target -Force
        $bytes = [IO.File]::ReadAllBytes($target)
        if ($bytes.Length -lt 24 -or $bytes[0] -ne 137 -or $bytes[1] -ne 80 -or $bytes[2] -ne 78 -or $bytes[3] -ne 71) {
            throw "capture is not a PNG for $tag"
        }
        $width = [System.Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($bytes, 16))
        $height = [System.Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($bytes, 20))
        if ($width -ne $size.Width -or $height -ne $size.Height) { throw "wrong PNG dimensions for $tag`: ${width}x${height}" }
        Write-Output "capture=$target size=${width}x${height} fixture_bookmark=Demo node sidebar_width=204"
        Write-Output $driverText
    }
}
finally {
    foreach ($name in $oldEnv.Keys) {
        [Environment]::SetEnvironmentVariable($name, $oldEnv[$name], 'Process')
    }
    if (Test-Path -LiteralPath $profile -PathType Container) {
        Remove-Item -LiteralPath $profile -Recurse -Force
    }
}
