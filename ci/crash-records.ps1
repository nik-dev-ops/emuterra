# Read the Windows crash records of a test run; used by ci/test.sh.

param(
    [Parameter(Mandatory = $true)][string]$Since,
    [string]$Pattern = '',
    [int]$EventMinutes = 0
)
$ErrorActionPreference = 'Continue'
$sincets = [DateTime]::Parse($Since)
"label=$Since pattern=$Pattern"
foreach ($id in 1000, 1001) {
    $e = @(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = $id; StartTime = $sincets } -ErrorAction SilentlyContinue)
    if ($Pattern -ne '') {
        $e = @($e | Where-Object { $_.Message -match [regex]::Escape($Pattern) })
    }
    "EVENT-$id-COUNT=$($e.Count)"
    foreach ($x in $e) {
        $m = @($x.Message -split "`r?`n") | Where-Object { $_ -match '\S' }
        $flat = $m -join ' ~ '
        '  {0} [{1}] {2}' -f $x.TimeCreated.ToString('yyyy-MM-dd HH:mm:ss'), $x.ProviderName, $flat.Substring(0, [Math]::Min(300, $flat.Length))
    }
}
foreach ($root in 'C:\ProgramData\Microsoft\Windows\WER\ReportArchive', 'C:\ProgramData\Microsoft\Windows\WER\ReportQueue') {
    if (-not (Test-Path -LiteralPath $root)) { "  NO-ROOT=$root"; continue }
    $dirs = @(Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue |
            Where-Object { $_.LastWriteTime -ge $sincets })
    if ($Pattern -ne '') {
        $dirs = @($dirs | Where-Object { $_.Name -match [regex]::Escape($Pattern) })
    }
    "WER-REPORTS=$(Split-Path -Leaf $root):$($dirs.Count)"
    foreach ($d in ($dirs | Sort-Object LastWriteTime)) {
        "  $($d.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')) $($d.Name)"
        $wer = Join-Path $d.FullName 'Report.wer'
        if (Test-Path -LiteralPath $wer -ErrorAction SilentlyContinue) {
            try {
                $txt = [System.IO.File]::ReadAllText($wer)
                $kv = @{}
                foreach ($line in ($txt -split "`r?`n")) {
                    $i = $line.IndexOf('=')
                    if ($i -gt 0) { $kv[$line.Substring(0, $i)] = $line.Substring($i + 1) }
                }
                "    App=$($kv['NsAppName']) EventType=$($kv['EventType'])"
                $sigs = $kv.Keys | Where-Object { $_ -match '^Sig\[\d+\]\.Value$' } |
                    Sort-Object { [int]($_ -replace '\D', '') }
                foreach ($k in $sigs) { "    $k=$($kv[$k])" }
                $gl = @($kv.Keys | Where-Object { $_ -like 'LoadedModule*' } | ForEach-Object { $kv[$_] } |
                        Where-Object { $_ -match '(?i)atio6axx|nvoglv|opengl32|nvgluonx|atig6pxx' } | Sort-Object)
                if ($gl.Count -gt 0) { "    GL-MODULES=$($gl -join ', ')" }
            } catch {
                "    (Report.wer not readable by this token: $($_.Exception.GetType().Name))"
            }
        }
    }
}
