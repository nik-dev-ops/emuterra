# List the windows of a process; used by the private-desktop launcher.

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][int]$ProcId,
    [string]$DesktopName = '',
    [switch]$List,
    [switch]$Json,
    [string]$Out = '',
    [string]$OwnerOut = '',
    [string]$CaptureDir = '',
    [string]$Prefix = 'app',
    [switch]$AllWindows,
    [switch]$ExpectDialog,
    [int]$MinColors = 2,
    [int]$Retries = 1,
    [int]$WindowTimeoutSec = 30,
    [int]$SettleMs = 120
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$shared = Join-Path $PSScriptRoot 'lib\winit-windows.cs'
Add-Type -Path $shared -ReferencedAssemblies ([System.Drawing.Bitmap].Assembly.Location)

function Get-WindowRoles {
    param($windows)
    $owners = @($windows | Where-Object { $_.role -eq 'owner' })
    $dialogs = @($windows | Where-Object { $_.role -eq 'dialog' })
    return [pscustomobject]@{ owners = $owners; dialogs = $dialogs }
}

function Test-ExpectDialog {
    param($windows)
    $roles = Get-WindowRoles $windows
    $dialogs = @($roles.dialogs)
    $owners = @($roles.owners)
    if ($dialogs.Count -ne 1) {
        return [pscustomobject]@{
            ok = $false
            message = "expected exactly one dialog window, found $($dialogs.Count) (windows=$($windows.Count), owners=$($owners.Count))"
            dialog = $null
            main = $null
        }
    }
    $dialog = $dialogs[0]
    if ($dialog.owner -eq 0) {
        return [pscustomobject]@{ ok = $false; message = "the dialog window hwnd=$($dialog.hwnd) has no owner"; dialog = $dialog; main = $null }
    }
    $main = @($owners | Where-Object { $_.hwnd -eq $dialog.owner }) | Select-Object -First 1
    if ($null -eq $main) {
        return [pscustomobject]@{
            ok = $false
            message = "the dialog window hwnd=$($dialog.hwnd) is owned by hwnd=$($dialog.owner), which is not a visible owner window of pid $ProcId"
            dialog = $dialog
            main = $null
        }
    }
    if ($main.enabled) {
        return [pscustomobject]@{
            ok = $false
            message = "the dialog window hwnd=$($dialog.hwnd) is owned by main hwnd=$($main.hwnd) but the main window is still enabled"
            dialog = $dialog
            main = $main
        }
    }
    return [pscustomobject]@{
        ok = $true
        message = "dialog hwnd=$($dialog.hwnd) is owned by main hwnd=$($main.hwnd) and the main window is disabled"
        dialog = $dialog
        main = $main
    }
}

function Invoke-Capture {
    param($window, [string]$path)
    $last = $null
    for ($attempt = 0; $attempt -le $Retries; $attempt++) {
        if ($SettleMs -gt 0) {
            [void][WinitWindows]::RaiseWindowOnDesktop($DesktopName, [long]$window.hwnd)
            Start-Sleep -Milliseconds $SettleMs
        }
        $last = [WinitWindows]::CaptureOnDesktop($DesktopName, [long]$window.hwnd, $path, $MinColors)
        if ($last.printWindowOk -and -not $last.error) { return $last }
        if ($attempt -lt $Retries) { Start-Sleep -Milliseconds 150 }
    }
    return $last
}

function Get-OwnerSiblingPath {
    param([string]$path)
    $dir = Split-Path -Parent $path
    $stem = [IO.Path]::GetFileNameWithoutExtension($path)
    $ext = [IO.Path]::GetExtension($path)
    if (-not $ext) { $ext = '.png' }
    if ($dir) { return (Join-Path $dir ($stem + '-owner' + $ext)) }
    return ($stem + '-owner' + $ext)
}

$deadline = (Get-Date).AddSeconds($WindowTimeoutSec)
$windows = @()
$assertion = $null
while ($true) {
    $windows = @([WinitWindows]::ListOnDesktop($DesktopName, $ProcId))
    $assertion = Test-ExpectDialog $windows
    if ($ExpectDialog) {
        if ($assertion.ok) { break }
    } else {
        if ($windows.Count -gt 0) { break }
    }
    if ((Get-Date) -ge $deadline) { break }
    Start-Sleep -Milliseconds 50
}

$roles = Get-WindowRoles $windows
$owners = @($roles.owners)
$dialogs = @($roles.dialogs)

$selectedDialog = $null
$selectedOwner = $null
$panel = $null
$main = $null
if ($dialogs.Count -eq 1) {
    $selectedDialog = $dialogs[0]
    $selectedOwner = @($owners | Where-Object { $_.hwnd -eq $selectedDialog.owner }) | Select-Object -First 1
    if ($null -eq $selectedOwner -and $owners.Count -gt 0) {
        $selectedOwner = @($owners | Sort-Object { $_.rect.width * $_.rect.height } -Descending) | Select-Object -First 1
    }
    $main = $selectedOwner
    $panel = $selectedDialog
} elseif ($dialogs.Count -eq 0 -and $owners.Count -gt 0) {
    $selectedOwner = if ($owners.Count -eq 1) { $owners[0] } else {
        @($owners | Sort-Object { $_.rect.width * $_.rect.height } -Descending) | Select-Object -First 1
    }
    $main = $selectedOwner
    $panel = $selectedOwner
}

$pictures = New-Object System.Collections.ArrayList
$panelPicture = $null
$ownerPicture = $null
$composedPicture = $null
$failure = $null

function Add-PictureFailure {
    param($capture, [string]$path)
    if ($capture -and $capture.error) { return "hwnd=$($capture.hwnd) role=$($capture.role): $($capture.error) ($path)" }
    return "hwnd=$($capture.hwnd) role=$($capture.role): no picture"
}

if ($windows.Count -eq 0) {
    if ($ExpectDialog) {
        $assertion = [pscustomobject]@{ ok = $false; message = "no visible Window Class window for pid $ProcId on desktop '$DesktopName' within $WindowTimeoutSec s"; dialog = $null; main = $null }
    }
    $failure = "no visible Window Class window for pid $ProcId on desktop '$DesktopName' within $WindowTimeoutSec s"
} elseif ($ExpectDialog -and -not $assertion.ok) {
    $failure = $assertion.message
} else {
    if ($List -and $Out -eq '' -and $CaptureDir -eq '') {
    } elseif ($AllWindows) {
        $shots = @($windows | Where-Object { $_.rect.width -gt 200 -and $_.rect.height -gt 150 })
        if ($shots.Count -lt 2) {
            $failure = "the process has $($shots.Count) visible app window(s) larger than 200x150, and -AllWindows is a capture of all"
        } elseif ($Out -eq '') {
            $failure = "-AllWindows needs -Out"
        } else {
            $tempPics = @()
            $outDir = Split-Path -Parent $Out
            if ($outDir -and -not (Test-Path -LiteralPath $outDir)) { [void](New-Item -ItemType Directory -Path $outDir -Force) }
            foreach ($w in $shots) {
                $tile = Join-Path $outDir ("emuterra-app-window-" + [Guid]::NewGuid().ToString('N') + ".png")
                $cap = Invoke-Capture -window $w -path $tile
                [void]$pictures.Add($cap)
                if ($cap.error) { $failure = (Add-PictureFailure $cap $tile); break }
                $tempPics += @{ Capture = $cap; Window = $w; Path = $tile }
            }
            if (-not $failure) {
                $gap = 8
                $cw = $gap; $ch = 0
                foreach ($t in $tempPics) { $cw += $t.Capture.width + $gap; if ($t.Capture.height -gt $ch) { $ch = $t.Capture.height } }
                $ch += 2 * $gap
                $canvas = New-Object System.Drawing.Bitmap $cw, $ch
                $cg = [System.Drawing.Graphics]::FromImage($canvas)
                $cg.Clear([System.Drawing.Color]::FromArgb(32, 32, 32))
                $px = $gap
                foreach ($t in $tempPics) {
                    $img = [System.Drawing.Image]::FromFile($t.Path)
                    $cg.DrawImage($img, $px, $gap, $img.Width, $img.Height)
                    $px += $img.Width + $gap
                    $img.Dispose()
                }
                $cg.Dispose()
                $seen = New-Object 'System.Collections.Generic.HashSet[int]'
                for ($y = 0; $y -lt $canvas.Height; $y += 7) {
                    for ($x = 0; $x -lt $canvas.Width; $x += 7) { [void]$seen.Add($canvas.GetPixel($x, $y).ToArgb()) }
                }
                $colors = $seen.Count
                if ($colors -lt [Math]::Max(2, $MinColors)) {
                    $failure = "flat composed picture: $colors distinct colour(s) ($Out)"
                } else {
                    $dir = Split-Path -Parent $Out
                    if ($dir -and -not (Test-Path -LiteralPath $dir)) { [void](New-Item -ItemType Directory -Path $dir -Force) }
                    $canvas.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
                }
                $canvas.Dispose()
                foreach ($t in $tempPics) { Remove-Item -LiteralPath $t.Path -Force -ErrorAction SilentlyContinue }
                if (-not $failure) {
                    $composedPicture = [pscustomobject]@{
                        hwnd = 0; role = 'all'; title = "all app windows"; path = $Out
                        width = $cw; height = $ch; bytes = (Get-Item -LiteralPath $Out).Length
                        distinctColors = $colors; printWindowOk = $true; error = $null
                    }
                }
            }
        }
    } else {
        if ($dialogs.Count -gt 1) {
            $failure = "$($dialogs.Count) dialog windows are open; the panel picture is ambiguous"
        } else {
            if ($CaptureDir -ne '') {
                if (-not (Test-Path -LiteralPath $CaptureDir)) { [void](New-Item -ItemType Directory -Path $CaptureDir -Force) }
                foreach ($w in $windows) {
                    $path = Join-Path $CaptureDir ("{0}-{1}-{2}.png" -f $Prefix, $w.role, $w.hwnd)
                    $cap = Invoke-Capture -window $w -path $path
                    [void]$pictures.Add($cap)
                    if ($cap.error) { $failure = (Add-PictureFailure $cap $path); break }
                }
            }
            if (-not $failure -and $Out -ne '') {
                if ($null -eq $panel) {
                    $failure = "no panel window was found for pid $ProcId"
                } else {
                    $cap = Invoke-Capture -window $panel -path $Out
                    $panelPicture = $cap
                    [void]$pictures.Add($cap)
                    if ($cap.error) { $failure = (Add-PictureFailure $cap $Out) }
                    if (-not $failure -and $selectedDialog -ne $null) {
                        if ($null -eq $selectedOwner) {
                            $failure = "the dialog window hwnd=$($selectedDialog.hwnd) has no visible owner window to photograph"
                        } else {
                            $ownerPath = if ($OwnerOut -ne '') { $OwnerOut } else { Get-OwnerSiblingPath $Out }
                            $ocap = Invoke-Capture -window $selectedOwner -path $ownerPath
                            $ownerPicture = $ocap
                            [void]$pictures.Add($ocap)
                            if ($ocap.error) { $failure = (Add-PictureFailure $ocap $ownerPath) }
                        }
                    } elseif (-not $failure -and $OwnerOut -ne '') {
                        $ocap = Invoke-Capture -window $selectedOwner -path $OwnerOut
                        $ownerPicture = $ocap
                        [void]$pictures.Add($ocap)
                        if ($ocap.error) { $failure = (Add-PictureFailure $ocap $OwnerOut) }
                    }
                }
            }
        }
    }
}

$result = [pscustomobject]@{
    processId = $ProcId
    desktop = if ($DesktopName -ne '') { $DesktopName } else { $null }
    class = 'Window Class'
    windows = @($windows)
    owners = @($owners)
    dialogs = @($dialogs)
    main = $main
    panel = $panel
    pictures = @($pictures)
    expectDialog = if ($ExpectDialog) {
        [pscustomobject]@{ checked = $true; ok = $assertion.ok; message = $assertion.message }
    } else { $null }
}

if ($Json) {
    Write-Output ($result | ConvertTo-Json -Compress -Depth 8)
} else {
    foreach ($w in $windows) {
        Write-Output ("window hwnd={0} pid={1} role={2} title={3} rect={4},{5},{6},{7} enabled={8} owner={9} iconic={10}" -f `
            $w.hwnd, $w.pid, $w.role, $w.title, $w.rect.x, $w.rect.y, $w.rect.width, $w.rect.height, $w.enabled, $w.owner, $w.iconic)
    }
    if ($owners.Count -gt 0) { Write-Output ("owner_hwnd={0}" -f $owners[0].hwnd) } else { Write-Output "owner_hwnd=0" }
    Write-Output ("dialog_count={0}" -f $dialogs.Count)
    if ($ExpectDialog) {
        Write-Output ("expect_dialog={0} message={1}" -f $(if ($assertion.ok) { 'pass' } else { 'fail' }), $assertion.message)
    }
    foreach ($p in $pictures) {
        write-output ("picture hwnd={0} role={1} title={2} path={3} width={4} height={5} bytes={6} distinct_colors={7} printwindow_ok={8}" -f `
            $p.hwnd, $p.role, $p.title, $p.path, $p.width, $p.height, $p.bytes, $p.distinctColors, $p.printWindowOk)
    }
    if ($composedPicture) {
        Write-Output ("windows={0} saved={1} size={2}x{3} distinct_colors={4}" -f $shots.Count, $Out, $composedPicture.width, $composedPicture.height, $composedPicture.distinctColors)
    } elseif ($panelPicture -and -not $failure) {
        Write-Output ("printwindow_ok={0} size={1}x{2} distinct_colors={3} method=PrintWindow(2)" -f `
            $panelPicture.printWindowOk, $panelPicture.width, $panelPicture.height, $panelPicture.distinctColors)
        Write-Output ("saved={0}" -f $Out)
        if ($ownerPicture) { Write-Output ("owner_saved={0}" -f $ownerPicture.path) }
    }
}

if ($failure) {
    if ($Json) { [Console]::Error.WriteLine("FAIL: {0}" -f $failure) }
    else { Write-Output ("FAIL: {0}" -f $failure) }
    if ($ExpectDialog -and $failure) { exit 9 }
    if ($failure -like '*flat picture*' -or $failure -like '*flat composed picture*') { exit 6 }
    if ($failure -like '*visible app window*') { exit 7 }
    if ($failure -like '*dialog windows are open*') { exit 8 }
    if ($failure -like '*no visible Window Class window*') { exit 3 }
    exit 1
}
exit 0
