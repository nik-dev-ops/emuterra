# Start a program on a private Windows desktop, so no window appears on screen.

[CmdletBinding()]
param(
    [string]$Executable = '',
    [string]$ArgumentsJson = '[]',
    [string]$EnvironmentJson = '{}',
    [string]$WorkingDirectory = '',
    [string]$InspectDesktopName = '',
    [int]$InspectDesktopPid = 0,
    [int]$InspectDesktopChildrenPid = 0,
    [int]$InspectAppWindowsPid = 0,
    [switch]$InspectAppWindowsList,
    [switch]$InspectAppWindowsJson,
    [string]$InspectAppWindowsOut = '',
    [string]$InspectAppWindowsOwnerOut = '',
    [string]$InspectAppWindowsCaptureDir = '',
    [switch]$InspectAppWindowsExpectDialog,
    [int]$InspectAppWindowsTimeoutSec = 0,
    [int]$CheckDefaultDesktopPid = 0,
    [string]$GuardReferenceDesktopName = '',
    [switch]$SelfTestGuard,
    [switch]$GuardProbeChild,
    [switch]$GuardProbeParent
)

$ErrorActionPreference = 'Stop'
$arguments = @((ConvertFrom-Json -InputObject $ArgumentsJson))
$environment = ConvertFrom-Json -InputObject $EnvironmentJson

$native = @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public class PrivateDesktopWindowInfo {
    public long hwnd { get; set; }
    public int pid { get; set; }
    public string image { get; set; }
    public int threadId { get; set; }
    public string windowClass { get; set; }
    public string title { get; set; }
    public string threadDesktop { get; set; }
}

public static class PrivateDesktopNative {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct STARTUPINFO { public int cb; public string reserved, desktop, title; public int x,y,xSize,ySize,xCount,yCount,fill,flags; public short show,reserved2; public IntPtr reservedPtr,stdin,stdout,stderr; }
    [StructLayout(LayoutKind.Sequential)] struct PROCESS_INFORMATION { public IntPtr process, thread; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int left, top, right, bottom; }
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr CreateDesktopW(string name,string device,IntPtr devmode,int flags,uint access,IntPtr security);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr OpenDesktopW(string name,uint flags,bool inherit,uint access);
    [DllImport("user32.dll", SetLastError=true)] static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("user32.dll",SetLastError=true)] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool EnumDesktopWindows(IntPtr desktop, EnumProc callback,IntPtr data);
    [DllImport("user32.dll",SetLastError=true)] static extern bool EnumChildWindows(IntPtr parent,EnumProc callback,IntPtr data);
    delegate bool EnumProc(IntPtr hwnd,IntPtr data);
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint tid);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool CreateProcessW(string app,StringBuilder command,IntPtr pa,IntPtr ta,bool inherit,uint flags,IntPtr env,string cwd,ref STARTUPINFO si,out PROCESS_INFORMATION pi);
    [DllImport("kernel32.dll",SetLastError=true)] static extern uint WaitForSingleObject(IntPtr handle,uint ms);
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool GetExitCodeProcess(IntPtr process,out uint code);
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool TerminateProcess(IntPtr process,uint code);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out int pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr hwnd,StringBuilder text,int max);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll",SetLastError=true)] static extern bool GetWindowRect(IntPtr hwnd,out RECT rect);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd,StringBuilder text,int max);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool GetUserObjectInformationW(IntPtr handle,int index,StringBuilder info,int length,out int needed);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr CreateWindowExW(uint exStyle,string className,string windowName,uint style,int x,int y,int width,int height,IntPtr parent,IntPtr menu,IntPtr instance,IntPtr param);
    [DllImport("kernel32.dll",SetLastError=true)] static extern IntPtr OpenProcess(uint access,bool inherit,int pid);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool QueryFullProcessImageNameW(IntPtr process,uint flags,StringBuilder image,ref uint size);
    public static IntPtr Foreground() { return GetForegroundWindow(); }
    public static int ForegroundPid() { int pid; GetWindowThreadProcessId(GetForegroundWindow(),out pid); return pid; }
    public static IntPtr CurrentDesktop() { return GetThreadDesktop(GetCurrentThreadId()); }
    public static IntPtr CreateProbeDesktop(string name) {
        IntPtr desktop=CreateDesktopW(name,null,IntPtr.Zero,0,0x0001|0x0002|0x0040|0x0080,IntPtr.Zero);
        if(desktop==IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),"CreateDesktopW failed for guard self-test");
        return desktop;
    }
    public static void CloseProbeDesktop(IntPtr desktop) { CloseDesktop(desktop); }
    public static bool HasWindowOnDesktopForPid(IntPtr desktop,int wanted) {
        bool found=false; EnumProc cb=delegate(IntPtr hwnd,IntPtr data) { int owner; GetWindowThreadProcessId(hwnd,out owner); if(owner==wanted){found=true;return false;} return true; };
        EnumDesktopWindows(desktop,cb,IntPtr.Zero); return found;
    }
    public static bool HasWindowOnDesktopForPids(IntPtr desktop,int[] wantedPids) {
        var wanted=new HashSet<int>(wantedPids); bool found=false;
        EnumProc cb=delegate(IntPtr hwnd,IntPtr data) { int owner; GetWindowThreadProcessId(hwnd,out owner); if(wanted.Contains(owner)){found=true;return false;} return true; };
        EnumDesktopWindows(desktop,cb,IntPtr.Zero); return found;
    }
    public static string[] Windows(IntPtr desktop) {
        var rows=new List<string>(); EnumProc cb=delegate(IntPtr hwnd,IntPtr data) { int pid; GetWindowThreadProcessId(hwnd,out pid); var cls=new StringBuilder(256);var title=new StringBuilder(512);GetClassNameW(hwnd,cls,cls.Capacity);GetWindowTextW(hwnd,title,title.Capacity);rows.Add(pid+"|"+cls.ToString()+"|"+title.ToString());return true; };
        EnumDesktopWindows(desktop,cb,IntPtr.Zero);return rows.ToArray();
    }
    static string DesktopName(IntPtr desktop) {
        if(desktop==IntPtr.Zero)return "<unavailable>";
        var name=new StringBuilder(256);int needed;
        if(!GetUserObjectInformationW(desktop,2,name,name.Capacity*2,out needed))return "<unavailable:"+Marshal.GetLastWin32Error()+">";
        return name.ToString();
    }
    static string ImageName(int pid) {
        IntPtr process=OpenProcess(0x1000,false,pid);
        if(process==IntPtr.Zero)return "<unavailable:"+Marshal.GetLastWin32Error()+">";
        try {
            var image=new StringBuilder(1024);uint size=(uint)image.Capacity;
            if(!QueryFullProcessImageNameW(process,0,image,ref size))return "<unavailable:"+Marshal.GetLastWin32Error()+">";
            return System.IO.Path.GetFileName(image.ToString());
        } finally { CloseHandle(process); }
    }
    public static string[] ChildWindows(IntPtr desktop,long[] parents) {
        string[] rows=null; Exception failure=null;
        var thread=new Thread(delegate() {
            if(!SetThreadDesktop(desktop)) { failure=new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),"SetThreadDesktop failed for private child-window inspection"); return; }
            var found=new List<string>();
            foreach(long parent in parents) EnumChildWindows(new IntPtr(parent),(hwnd,data)=> {
                var cls=new StringBuilder(256);GetClassNameW(hwnd,cls,cls.Capacity);
                RECT rect;GetWindowRect(hwnd,out rect);
                found.Add(cls.ToString()+"|"+IsWindowVisible(hwnd)+"|"+(rect.right-rect.left)+"x"+(rect.bottom-rect.top));
                return true;
            },IntPtr.Zero);
            rows=found.ToArray();
        });
        thread.IsBackground=true;thread.Start();thread.Join();
        if(failure!=null)throw failure;
        return rows??new string[0];
    }
    public static PrivateDesktopWindowInfo[] WindowsForPids(IntPtr desktop,int[] wantedPids) {
        var wanted=new HashSet<int>(wantedPids);var rows=new List<PrivateDesktopWindowInfo>();
        EnumProc cb=delegate(IntPtr hwnd,IntPtr data) {
            int pid;uint threadId=GetWindowThreadProcessId(hwnd,out pid);
            if(wanted.Contains(pid)) {
                var cls=new StringBuilder(256);var title=new StringBuilder(1024);
                GetClassNameW(hwnd,cls,cls.Capacity);GetWindowTextW(hwnd,title,title.Capacity);
                rows.Add(new PrivateDesktopWindowInfo { hwnd=hwnd.ToInt64(),pid=pid,image=ImageName(pid),threadId=(int)threadId,windowClass=cls.ToString(),title=title.ToString(),threadDesktop=DesktopName(desktop) });
            }
            return true;
        };
        EnumDesktopWindows(desktop,cb,IntPtr.Zero);return rows.ToArray();
    }
    static IntPtr probeProcess=IntPtr.Zero;
    public static int StartProbeChild(string powershell,string script,string desktop,string cwd) {
        var command=new StringBuilder(Quote(powershell)+" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "+Quote(script)+" -GuardProbeChild");
        var startup=new STARTUPINFO();startup.cb=Marshal.SizeOf(typeof(STARTUPINFO));startup.desktop=@"WinSta0\"+desktop;startup.flags=1;startup.show=0;
        PROCESS_INFORMATION info=new PROCESS_INFORMATION();
        if(!CreateProcessW(powershell,command,IntPtr.Zero,IntPtr.Zero,false,0x00000400|0x08000000,IntPtr.Zero,cwd,ref startup,out info))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),"CreateProcessW failed for guard self-test child");
        probeProcess=info.process;CloseHandle(info.thread);return info.pid;
    }
    public static void StopProbeChild() {
        if(probeProcess!=IntPtr.Zero) { if(!Exited(probeProcess))Stop(probeProcess);CloseHandle(probeProcess);probeProcess=IntPtr.Zero; }
    }
    public static IntPtr CreateHiddenWindowOnCurrentThread(string title) {
        IntPtr hwnd=CreateWindowExW(0,"STATIC",title,0x80000000,0,0,32,32,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
        if(hwnd==IntPtr.Zero)throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),"CreateWindowExW failed for guard self-test child");
        return hwnd;
    }
    public static IntPtr Open(string name) { return OpenDesktopW(name,0,false,0x0001|0x0002|0x0040|0x0080); }
    public static void CloseOpened(IntPtr desktop) { CloseDesktop(desktop); }
    public static IntPtr[] Launch(string exe,string[] args,string[] env,string cwd,ref int pid,ref string name) {
        IntPtr[] result = null; Exception error = null; int localPid=0; string localName=null;
        var thread = new Thread(delegate() {
            IntPtr desktop=IntPtr.Zero; PROCESS_INFORMATION pi=new PROCESS_INFORMATION();
            try {
                localName="EmuterraDesktop_"+Guid.NewGuid().ToString("N");
                desktop=CreateDesktopW(localName,null,IntPtr.Zero,0,0x0001|0x0002|0x0040|0x0080,IntPtr.Zero);
                if(desktop==IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(),"CreateDesktopW failed");
                var cmd=new StringBuilder(Quote(exe)); foreach(var arg in args) cmd.Append(" ").Append(Quote(arg));
                Array.Sort(env,StringComparer.OrdinalIgnoreCase);
                var block=new StringBuilder(); foreach(var entry in env) block.Append(entry).Append('\0'); block.Append('\0');
                IntPtr envPtr=Marshal.StringToHGlobalUni(block.ToString());
                try {
                    var si=new STARTUPINFO(); si.cb=Marshal.SizeOf(typeof(STARTUPINFO)); si.desktop=@"WinSta0\"+localName;
                    if(!CreateProcessW(exe,cmd,IntPtr.Zero,IntPtr.Zero,false,0x00000400,envPtr,cwd,ref si,out pi))
                        throw new InvalidOperationException("CreateProcessW failed; Win32="+Marshal.GetLastWin32Error());
                    localPid=pi.pid; result=new IntPtr[]{desktop,pi.process,pi.thread}; desktop=IntPtr.Zero; pi.process=IntPtr.Zero; pi.thread=IntPtr.Zero;
                } finally { Marshal.FreeHGlobal(envPtr); }
            } catch(Exception ex) { error=ex; }
            finally { if(pi.thread!=IntPtr.Zero)CloseHandle(pi.thread); if(pi.process!=IntPtr.Zero)CloseHandle(pi.process); if(desktop!=IntPtr.Zero)CloseDesktop(desktop); }
        });
        thread.IsBackground=true; thread.Start(); thread.Join();
        if(error!=null) throw error; pid=localPid; name=localName; return result;
    }
    static string Quote(string s) { var b=new StringBuilder("\""); int slash=0; foreach(char c in s) { if(c=='\\'){slash++;continue;} if(c=='\"'){b.Append('\\',slash*2+1).Append('\"');slash=0;continue;} b.Append('\\',slash).Append(c);slash=0;} b.Append('\\',slash*2).Append('\"');return b.ToString(); }
    public static bool Exited(IntPtr process) { return WaitForSingleObject(process,0)==0; }
    public static uint ExitCode(IntPtr process) { uint code; if (!GetExitCodeProcess(process,out code)) throw new InvalidOperationException("GetExitCodeProcess failed: "+Marshal.GetLastWin32Error()); return code; }
    public static void Stop(IntPtr process) { TerminateProcess(process,1); WaitForSingleObject(process,5000); }
    public static bool Close(IntPtr desktop,IntPtr process,IntPtr thread) { CloseHandle(thread); CloseHandle(process); return CloseDesktop(desktop); }
}
'@
Add-Type -TypeDefinition $native -Language CSharp

if ($GuardProbeChild) {
    [void][PrivateDesktopNative]::CreateHiddenWindowOnCurrentThread("Private desktop guard self-test")
    Start-Sleep -Seconds 60
    exit 0
}

if ($GuardProbeParent) {
    $referenceDesktopName = $env:EMUTERRA_PRIVATE_DESKTOP_GUARD_REFERENCE_DESKTOP
    if (-not $referenceDesktopName) { throw "guard probe parent needs the reference desktop name" }
    $powerShellExecutable = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $probeProcessId = [PrivateDesktopNative]::StartProbeChild($powerShellExecutable, $MyInvocation.MyCommand.Path, $referenceDesktopName, (Get-Location).Path)
    try {
        $reference = [PrivateDesktopNative]::Open($referenceDesktopName)
        if ($reference -eq [IntPtr]::Zero) { throw "guard probe parent could not open the reference desktop" }
        try {
            $deadline = [DateTime]::UtcNow.AddSeconds(60)
            $windowSeen = $false
            while (-not $windowSeen -and [DateTime]::UtcNow -lt $deadline) {
                $windowSeen = [PrivateDesktopNative]::HasWindowOnDesktopForPids($reference, [int[]]@($probeProcessId))
                if (-not $windowSeen) { Start-Sleep -Milliseconds 50 }
            }
        } finally { [PrivateDesktopNative]::CloseOpened($reference) }
        Start-Sleep -Milliseconds 3000
    }
    finally { [PrivateDesktopNative]::StopProbeChild() }
    exit 0
}

if ($SelfTestGuard) {
    $referenceDesktopName = "EmuterraGuardProbe_" + [Guid]::NewGuid().ToString("N")
    $desktop = [PrivateDesktopNative]::CreateProbeDesktop($referenceDesktopName)
    try {
        $powerShellExecutable = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        $processId = [PrivateDesktopNative]::StartProbeChild($powerShellExecutable, $MyInvocation.MyCommand.Path, $referenceDesktopName, (Get-Location).Path)
        try {
            $details = @()
            for ($attempt = 0; $attempt -lt 100 -and $details.Count -eq 0; $attempt += 1) {
                $details = @([PrivateDesktopNative]::WindowsForPids($desktop, [int[]]@($processId)))
                if ($details.Count -eq 0) { Start-Sleep -Milliseconds 50 }
            }
            $detected = [PrivateDesktopNative]::HasWindowOnDesktopForPids($desktop, [int[]]@($processId))
            $probeWindows = @($details | Where-Object { $_.title -eq "Private desktop guard self-test" })
            if (-not $detected -or $probeWindows.Count -ne 1) {
                $observed = ConvertTo-Json -InputObject @($details) -Compress -Depth 4
                throw "guard self-test expected one isolated hidden probe window (detected=$detected, count=$($probeWindows.Count), pid=$processId, desktop=$referenceDesktopName, details=$observed)"
            }
            if ($probeWindows[0].threadDesktop -ne $referenceDesktopName) { throw "guard self-test reported the wrong window desktop" }
            [PSCustomObject]@{
                detected = $detected
                processId = $processId
                referenceDesktop = $referenceDesktopName
                window = $probeWindows[0]
            } | ConvertTo-Json -Compress -Depth 4
        } finally {
            [PrivateDesktopNative]::StopProbeChild()
        }
    } finally {
        [PrivateDesktopNative]::CloseProbeDesktop($desktop)
    }
    exit 0
}

if ($InspectDesktopName) {
    if ($InspectAppWindowsPid -gt 0) {
        $helper = Join-Path $PSScriptRoot 'win-app-windows.ps1'
        $forward = @{
            ProcId = $InspectAppWindowsPid
            DesktopName = $InspectDesktopName
            WindowTimeoutSec = $InspectAppWindowsTimeoutSec
            List = [bool]$InspectAppWindowsList
            Json = [bool]$InspectAppWindowsJson
            ExpectDialog = [bool]$InspectAppWindowsExpectDialog
        }
        if ($InspectAppWindowsOut) { $forward['Out'] = $InspectAppWindowsOut }
        if ($InspectAppWindowsOwnerOut) { $forward['OwnerOut'] = $InspectAppWindowsOwnerOut }
        if ($InspectAppWindowsCaptureDir) { $forward['CaptureDir'] = $InspectAppWindowsCaptureDir }
        & $helper @forward
        exit $LASTEXITCODE
    }
    $inspect = [PrivateDesktopNative]::Open($InspectDesktopName)
    if ($inspect -eq [IntPtr]::Zero) { throw "OpenDesktopW failed for private desktop; Win32=$([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
    try {
        if ($InspectDesktopChildrenPid -gt 0) {
            $windows = @([PrivateDesktopNative]::WindowsForPids($inspect, [int[]]@($InspectDesktopChildrenPid)))
            $parents = [long[]]@($windows | ForEach-Object { $_.hwnd })
            [PrivateDesktopNative]::ChildWindows($inspect, $parents) | ConvertTo-Json -Compress
        } elseif ($InspectDesktopPid -gt 0) {
            [PrivateDesktopNative]::WindowsForPids($inspect, [int[]]@($InspectDesktopPid)) | ConvertTo-Json -Compress -Depth 4
        } else {
            [PrivateDesktopNative]::Windows($inspect) | ConvertTo-Json -Compress
        }
    }
    finally { [PrivateDesktopNative]::CloseOpened($inspect) }
    exit 0
}
if ($CheckDefaultDesktopPid -gt 0) {
    [PrivateDesktopNative]::HasWindowOnDesktopForPid([PrivateDesktopNative]::CurrentDesktop(),$CheckDefaultDesktopPid)
    exit 0
}

$Executable = [IO.Path]::GetFullPath($Executable)
if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { throw "Executable not found: $Executable" }
if (-not $WorkingDirectory) { $WorkingDirectory = Split-Path -Parent $Executable }
$WorkingDirectory = [IO.Path]::GetFullPath($WorkingDirectory)

$before = [PrivateDesktopNative]::Foreground()
$envPairs = [System.Collections.Generic.List[string]]::new()
$allEnv = [System.Collections.Generic.Dictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
Get-ChildItem Env: | ForEach-Object { $allEnv[$_.Name] = $_.Value }
foreach ($property in $environment.PSObject.Properties) { if ($null -eq $property.Value) { [void]$allEnv.Remove([string]$property.Name) } else { $allEnv[[string]$property.Name] = [string]$property.Value } }
foreach ($key in $allEnv.Keys) { $envPairs.Add("$key=$($allEnv[$key])") }
$guardReferenceDesktop = [IntPtr]::Zero
if ($GuardReferenceDesktopName) { $guardReferenceDesktop = [PrivateDesktopNative]::CreateProbeDesktop($GuardReferenceDesktopName) }
$pidValue = 0
$desktopName = ''
try {
    $handles = [PrivateDesktopNative]::Launch($Executable, [string[]]$arguments, $envPairs.ToArray(), $WorkingDirectory, [ref]$pidValue, [ref]$desktopName)
} catch {
    if ($guardReferenceDesktop -ne [IntPtr]::Zero) { [PrivateDesktopNative]::CloseProbeDesktop($guardReferenceDesktop) }
    throw
}
Write-Output "PRIVATE_DESKTOP_PID=$pidValue DESKTOP=$desktopName"
$exitCode = 0
$foregroundTestTreeSeen = $false
$ownerForegroundChanged = $false
$applicationExitCode = 0
$foundDefaultWindow = $false
$defaultDesktopWindowDetails = @{}
$testProcessIds = @($pidValue)
if ($guardReferenceDesktop -ne [IntPtr]::Zero) { $defaultDesktop = $guardReferenceDesktop }
else { $defaultDesktop = [PrivateDesktopNative]::CurrentDesktop() }
$lastForeground = $before
$nextTreeRefresh = [DateTime]::UtcNow
function Update-TestProcessTree {
    $script:processSnapshot = @(Get-CimInstance -ClassName Win32_Process | Select-Object ProcessId,ParentProcessId)
    $script:testProcessIds = @($pidValue)
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($pidValue)
    do {
        $changed = $false
        foreach ($process in $script:processSnapshot) {
            if ($ids.Contains([int]$process.ParentProcessId) -and $ids.Add([int]$process.ProcessId)) { $changed = $true }
        }
    } while ($changed)
    $script:testProcessIds = @($ids)
}
function Record-DefaultDesktopWindows {
    $details = @([PrivateDesktopNative]::WindowsForPids($defaultDesktop,[int[]]$testProcessIds))
    foreach ($detail in $details) {
        $key = "$($detail.pid)|$($detail.hwnd)"
        $script:defaultDesktopWindowDetails[$key] = $detail
    }
    if ($details.Count -gt 0) { $script:foundDefaultWindow = $true }
}
try {
    while (-not [PrivateDesktopNative]::Exited($handles[1])) {
        if ([DateTime]::UtcNow -ge $nextTreeRefresh) {
            Update-TestProcessTree
            Record-DefaultDesktopWindows
            $nextTreeRefresh = [DateTime]::UtcNow.AddMilliseconds(100)
        }
        $foreground = [PrivateDesktopNative]::Foreground()
        $foregroundPid = [PrivateDesktopNative]::ForegroundPid()
        if ($foregroundPid -in $testProcessIds) { $foregroundTestTreeSeen = $true }
        elseif ($foreground -ne $lastForeground -and $foregroundPid -gt 0) { $ownerForegroundChanged = $true }
        $lastForeground = $foreground
        Start-Sleep -Milliseconds 50
    }
    $applicationExitCode = [PrivateDesktopNative]::ExitCode($handles[1])
} finally {
    Update-TestProcessTree
    Record-DefaultDesktopWindows
    $foreground = [PrivateDesktopNative]::Foreground()
    $foregroundPid = [PrivateDesktopNative]::ForegroundPid()
    if ($foregroundPid -in $testProcessIds) { $foregroundTestTreeSeen = $true }
    elseif ($foreground -ne $lastForeground -and $foregroundPid -gt 0) { $ownerForegroundChanged = $true }
    $closed = [PrivateDesktopNative]::Close($handles[0],$handles[1],$handles[2])
    if ($guardReferenceDesktop -ne [IntPtr]::Zero) { [PrivateDesktopNative]::CloseProbeDesktop($guardReferenceDesktop) }
    Write-Output "OWNER_FOREGROUND_CHANGED=$ownerForegroundChanged"
    Write-Output "FOREGROUND_TEST_PROCESS_TREE=$foregroundTestTreeSeen"
    Write-Output "DEFAULT_DESKTOP_TEST_WINDOWS=$foundDefaultWindow"
    if ($defaultDesktopWindowDetails.Count -gt 0) {
        $windowDetailsJson = ConvertTo-Json -InputObject @($defaultDesktopWindowDetails.Values) -Compress -Depth 4
    } else {
        $windowDetailsJson = "[]"
    }
    Write-Output "DEFAULT_DESKTOP_TEST_WINDOW_DETAILS=$windowDetailsJson"
    Write-Output "PRIVATE_DESKTOP_CLOSED=$closed"
    Write-Output "APPLICATION_EXIT_CODE=$applicationExitCode"
    if ($foregroundTestTreeSeen -or $foundDefaultWindow) { $exitCode = 73 }
}
exit $exitCode
