# Send input to a window on a private Windows desktop.

[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)][string]$BinaryPath,
  [Parameter(Mandatory = $true)][string]$RunDirectory,
  [string]$Menu = 'Sessions',
  [string]$TargetKind = '',
  [string]$TargetName = '',
  [string]$Row = '',
  [string]$TypeText = '',
  [string]$SshConfigPath = '',
  [string]$DemoState = '',
  [switch]$ProbeEscape,
  [switch]$ProbeOcclusion,
  [switch]$CaptureWindow,
  [switch]$SweepVisible,
  [int]$ResizeWidth = 0,
  [int]$ResizeHeight = 0,
  [int]$TimeoutSec = 30
)

$ErrorActionPreference = 'Stop'
$BinaryPath = [IO.Path]::GetFullPath($BinaryPath)
$RunDirectory = [IO.Path]::GetFullPath($RunDirectory)
if (-not (Test-Path -LiteralPath $BinaryPath -PathType Leaf)) { throw "GUI binary not found: $BinaryPath" }
if (-not (Test-Path -LiteralPath $RunDirectory -PathType Container)) { [void](New-Item -ItemType Directory -Path $RunDirectory -Force) }
if (($ResizeWidth -eq 0) -ne ($ResizeHeight -eq 0)) { throw 'ResizeWidth and ResizeHeight must either both be zero or both be positive' }
if ($ProbeOcclusion -and -not $CaptureWindow) { throw '-ProbeOcclusion requires -CaptureWindow so before/covered/after frames can be compared' }

$capture = Join-Path $RunDirectory 'capture'
$sshConfig = Join-Path $RunDirectory 'ssh_config'
if ([string]::IsNullOrWhiteSpace($SshConfigPath)) {
    [IO.File]::WriteAllText($sshConfig, "Host example.invalid`n  HostName 192.0.2.44`n  User demo`n", [Text.UTF8Encoding]::new($false))
} else {
    $sshConfig = [IO.Path]::GetFullPath($SshConfigPath)
    if (-not (Test-Path -LiteralPath $sshConfig -PathType Leaf)) { throw "ssh config not found: $sshConfig" }
}
$hits = Join-Path $RunDirectory 'hits.txt'
[void](New-Item -ItemType Directory -Path $capture -Force)

$native = @'
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Diagnostics;
using System.Threading;
using System.Drawing;
using System.Drawing.Imaging;

public static class EmuterraVirtualInput {
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct STARTUPINFO {
        public int cb; public string lpReserved; public string lpDesktop; public string lpTitle;
        public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute;
        public int dwFlags; public short wShowWindow; public short cbReserved2;
        public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
    }
    [StructLayout(LayoutKind.Sequential)] public struct PROCESS_INFORMATION {
        public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId;
    }
    public delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);
    [UnmanagedFunctionPointer(CallingConvention.Winapi)] delegate IntPtr WindowProc(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct WNDCLASSEX {
        public int cbSize; public uint style; public IntPtr lpfnWndProc; public int cbClsExtra, cbWndExtra;
        public IntPtr hInstance, hIcon, hCursor, hbrBackground; public string lpszMenuName, lpszClassName; public IntPtr hIconSm;
    }
    static WindowProc CoverProc = delegate(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam) {
        return DefWindowProcW(hwnd, message, wParam, lParam);
    };
    static string CoverClassName;

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateDesktopW(string name, string device, IntPtr devmode,
                                        int flags, uint access, IntPtr security);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr GetThreadDesktop(uint threadId);
    [DllImport("user32.dll", SetLastError = true)] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll", SetLastError = true)] static extern bool EnumDesktopWindows(
        IntPtr desktop, EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int max);
    static bool IsAppWindow(IntPtr hwnd, int pid) {
        int ownerPid; GetWindowThreadProcessId(hwnd, out ownerPid);
        if (ownerPid != pid || !IsWindowVisible(hwnd)) return false;
        var name = new StringBuilder(256); GetClassNameW(hwnd, name, name.Capacity);
        return name.ToString() == "Window Class";
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(
        IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll", SetLastError = true)] static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll", SetLastError = true)] static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll", SetLastError = true)] static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll", SetLastError = true)] static extern bool PostMessageW(
        IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern short VkKeyScanW(char ch);
    [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint code, uint mapType);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SetWindowPos(
        IntPtr hwnd, IntPtr insertAfter, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern ushort RegisterClassExW(ref WNDCLASSEX wc);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool UnregisterClassW(string name, IntPtr instance);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateWindowExW(
        uint exStyle, string className, string windowName, uint style, int x, int y, int width, int height,
        IntPtr parent, IntPtr menu, IntPtr instance, IntPtr parameter);
    [DllImport("user32.dll", SetLastError = true)] static extern bool DestroyWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr DefWindowProcW(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string moduleName);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessW(string app, StringBuilder command, IntPtr processAttributes,
        IntPtr threadAttributes, bool inheritHandles, uint flags, IntPtr environment,
        string currentDirectory, ref STARTUPINFO startup, out PROCESS_INFORMATION info);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool TerminateProcess(IntPtr process, uint code);
    [DllImport("kernel32.dll", SetLastError = true)] static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr hwnd, ref POINT point);

    const uint DesktopAccess = 0x0001 | 0x0002 | 0x0040 | 0x0080;
    const uint CreateUnicodeEnvironment = 0x00000400;
    const int StartfUseShowWindow = 0x00000001;
    const short SwShowNoActivate = 4;
    const uint WmMouseMove = 0x0200, WmLButtonDown = 0x0201, WmLButtonUp = 0x0202;
    const uint WmKeyDown = 0x0100, WmKeyUp = 0x0101;
    static readonly ConcurrentQueue<string> TargetTrace = new ConcurrentQueue<string>();
    static readonly ConcurrentQueue<string> PostTrace = new ConcurrentQueue<string>();
    static IntPtr WorkerDesktop = IntPtr.Zero;
    static int WorkerPid = 0;
    static string Stamp() { return Stopwatch.GetTimestamp().ToString(System.Globalization.CultureInfo.InvariantCulture); }

    sealed class WindowSearch { public int Pid; public IntPtr Hwnd; }
    static IntPtr FindWindow(IntPtr desktop, int pid) {
        var found = new WindowSearch { Pid = pid };
        EnumWindowsProc callback = delegate(IntPtr hwnd, IntPtr unused) {
            if (IsAppWindow(hwnd, found.Pid)) { found.Hwnd = hwnd; return false; }
            return true;
        };
        EnumDesktopWindows(desktop, callback, IntPtr.Zero);
        return found.Hwnd;
    }
    static string Quote(string value) {
        var b = new StringBuilder("\""); int slashes = 0;
        foreach (char c in value) {
            if (c == '\\') { slashes++; continue; }
            if (c == '"') { b.Append('\\', slashes * 2 + 1).Append('"'); slashes = 0; continue; }
            b.Append('\\', slashes).Append(c); slashes = 0;
        }
        b.Append('\\', slashes * 2).Append('"');
        return b.ToString();
    }
    static bool TryTarget(string path, string kind, string wanted, out int x, out int y, out string line) {
        x = y = 0; line = null;
        if (!File.Exists(path)) return false;
        foreach (string candidate in ReadLines(path)) {
            if (!candidate.StartsWith(kind + " ", StringComparison.Ordinal)) continue;
            int nameAt = candidate.IndexOf("name=", StringComparison.Ordinal);
            if (nameAt < 0) continue;
            string name = candidate.Substring(nameAt + 5);
            string action = "";
            int actionAt = name.IndexOf(" action=", StringComparison.Ordinal);
            if (actionAt >= 0) { action = name.Substring(actionAt + 8); name = name.Substring(0, actionAt); }
            foreach (string tail in new[] { " label=", " kind=" }) {
                int cut = name.IndexOf(tail, StringComparison.Ordinal); if (cut >= 0) name = name.Substring(0, cut);
            }
            if (wanted.StartsWith("action:", StringComparison.Ordinal)) {
                if (!String.Equals(action.Trim(), wanted.Substring(7), StringComparison.Ordinal)) continue;
            } else if (!String.Equals(name, wanted, StringComparison.Ordinal)) continue;
            var mx = Regex.Match(candidate, @"(?:^| )x=([0-9.]+)");
            var my = Regex.Match(candidate, @"(?:^| )y=([0-9.]+)");
            var mw = Regex.Match(candidate, @"(?:^| )w=([0-9.]+)");
            var mh = Regex.Match(candidate, @"(?:^| )h=([0-9.]+)");
            if (!mx.Success || !my.Success || !mw.Success || !mh.Success) continue;
            x = (int)(Double.Parse(mx.Groups[1].Value, System.Globalization.CultureInfo.InvariantCulture) +
                      Double.Parse(mw.Groups[1].Value, System.Globalization.CultureInfo.InvariantCulture) / 2.0);
            y = (int)(Double.Parse(my.Groups[1].Value, System.Globalization.CultureInfo.InvariantCulture) +
                      Double.Parse(mh.Groups[1].Value, System.Globalization.CultureInfo.InvariantCulture) / 2.0);
            line = candidate; return true;
        }
        return false;
    }
    static string State(string path) {
        if (!File.Exists(path)) return "";
        string answer = "";
        foreach (string line in ReadLines(path)) if (line.StartsWith("state ", StringComparison.Ordinal)) answer = line;
        return answer;
    }
    static bool HasRows(string path) {
        if (!File.Exists(path)) return false;
        foreach (string line in ReadLines(path)) if (line.StartsWith("row ", StringComparison.Ordinal)) return true;
        return false;
    }
    static int RowCount(string path) {
        if (!File.Exists(path)) return 0;
        int count = 0; foreach (string line in ReadLines(path)) if (line.StartsWith("row ", StringComparison.Ordinal)) count++;
        return count;
    }
    static string[] TargetNames(string path, string kind) {
        var names = new System.Collections.Generic.List<string>();
        if (!File.Exists(path)) return names.ToArray();
        foreach (string line in ReadLines(path)) {
            if (!line.StartsWith(kind + " ", StringComparison.Ordinal)) continue;
            int at = line.IndexOf("name=", StringComparison.Ordinal); if (at < 0) continue;
            string name = line.Substring(at + 5);
            foreach (string tail in new[] { " action=", " label=", " kind=" }) { int cut = name.IndexOf(tail, StringComparison.Ordinal); if (cut >= 0) name = name.Substring(0, cut); }
            names.Add(name);
        }
        return names.ToArray();
    }
    static string RowNames(string path) {
        var names = new System.Collections.Generic.List<string>();
        if (!File.Exists(path)) return "";
        foreach (string line in ReadLines(path)) {
            if (!line.StartsWith("row ", StringComparison.Ordinal)) continue;
            int at = line.IndexOf("name=", StringComparison.Ordinal); if (at < 0) continue;
            string name = line.Substring(at + 5);
            foreach (string tail in new[] { " action=", " label=", " kind=" }) { int cut = name.IndexOf(tail, StringComparison.Ordinal); if (cut >= 0) name = name.Substring(0, cut); }
            names.Add(name);
        }
        return String.Join(" | ", names);
    }
    static bool Click(IntPtr hwnd, int x, int y) {
        var screen = new POINT { X = x, Y = y };
        if (ClientToScreen(hwnd, ref screen)) TargetTrace.Enqueue(screen.X + "," + screen.Y);
        IntPtr point = (IntPtr)((y << 16) | (x & 0xffff));
        PostTrace.Enqueue(Stamp());
        bool a = PostMessageW(hwnd, WmMouseMove, IntPtr.Zero, (IntPtr)((y << 16) | ((x + 1) & 0xffff)));
        PostTrace.Enqueue(Stamp());
        bool b = PostMessageW(hwnd, WmMouseMove, IntPtr.Zero, point);
        PostTrace.Enqueue(Stamp());
        bool right = RightNext; RightNext = false;
        bool c = PostMessageW(hwnd, right ? 0x0204u : WmLButtonDown, (IntPtr)(right ? 2 : 1), point);
        PostTrace.Enqueue(Stamp());
        bool d = PostMessageW(hwnd, right ? 0x0205u : WmLButtonUp, IntPtr.Zero, point);
        return a && b && c && d;
    }
    static bool Hover(IntPtr hwnd, int x, int y) {
        bool a = PostMessageW(hwnd, WmMouseMove, IntPtr.Zero, (IntPtr)((y << 16) | ((x + 1) & 0xffff)));
        bool b = PostMessageW(hwnd, WmMouseMove, IntPtr.Zero, (IntPtr)((y << 16) | (x & 0xffff)));
        return a && b;
    }
    static bool RightNext = Environment.GetEnvironmentVariable("EMUTERRA_NVI_RIGHT_TARGET") == "1";
    static bool PressEscape(IntPtr hwnd) {
        return PostMessageW(hwnd, WmKeyDown, (IntPtr)0x1b, (IntPtr)0x00010001) &&
               PostMessageW(hwnd, WmKeyUp, (IntPtr)0x1b, (IntPtr)0xc0010001);
    }
    static bool PostPlainKey(IntPtr hwnd, uint vk) {
        uint scan = MapVirtualKeyW(vk, 0);
        IntPtr down = (IntPtr)(1u | (scan << 16));
        IntPtr up = (IntPtr)(0xc0000001u | (scan << 16));
        return PostMessageW(hwnd, WmKeyDown, (IntPtr)vk, down) && PostMessageW(hwnd, WmKeyUp, (IntPtr)vk, up);
    }
    static bool PostPlainText(IntPtr hwnd, string text) {
        foreach (char ch in text) {
            short mapped = VkKeyScanW(ch);
            if (mapped == -1 || ((mapped >> 8) & 0xff) != 0) return false;
            if (!PostPlainKey(hwnd, (uint)(mapped & 0xff))) return false;
        }
        return PostPlainKey(hwnd, 0x0d);
    }
    static RECT ClientRect(IntPtr hwnd) {
        RECT rect; if (!GetClientRect(hwnd, out rect)) throw new InvalidOperationException("GetClientRect failed; Win32=" + Marshal.GetLastWin32Error());
        return rect;
    }
    static RECT OuterRect(IntPtr hwnd) {
        RECT rect; if (!GetWindowRect(hwnd, out rect)) throw new InvalidOperationException("GetWindowRect failed; Win32=" + Marshal.GetLastWin32Error());
        return rect;
    }
    static void ParkWindowOnPrivateDesktop(IntPtr hwnd) {
        RECT rect = OuterRect(hwnd); const uint SwpNoZOrder = 0x0004, SwpNoActivate = 0x0010;
        if (!SetWindowPos(hwnd, IntPtr.Zero, 10000, 10000, rect.Right - rect.Left, rect.Bottom - rect.Top, SwpNoZOrder | SwpNoActivate))
            throw new InvalidOperationException("SetWindowPos for private-desktop isolation failed; Win32=" + Marshal.GetLastWin32Error());
    }
    static IntPtr Cover(IntPtr target, out bool onTop) {
        RECT r = OuterRect(target); IntPtr instance = GetModuleHandleW(null);
        CoverClassName = "EmuterraVirtualCover_" + Guid.NewGuid().ToString("N");
        var wc = new WNDCLASSEX { cbSize = Marshal.SizeOf(typeof(WNDCLASSEX)), lpfnWndProc = Marshal.GetFunctionPointerForDelegate(CoverProc),
            hInstance = instance, lpszClassName = CoverClassName };
        if (RegisterClassExW(ref wc) == 0) throw new InvalidOperationException("RegisterClassExW failed; Win32=" + Marshal.GetLastWin32Error());
        IntPtr cover = CreateWindowExW(0x08000000, CoverClassName, "virtual-input occlusion probe", 0x80000000,
            r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top, IntPtr.Zero, IntPtr.Zero, instance, IntPtr.Zero);
        if (cover == IntPtr.Zero) throw new InvalidOperationException("CreateWindowExW for private cover failed; Win32=" + Marshal.GetLastWin32Error());
        const uint SwpNoActivate = 0x0010, SwpShowWindow = 0x0040;
        if (!SetWindowPos(cover, IntPtr.Zero, r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top, SwpNoActivate | SwpShowWindow))
            throw new InvalidOperationException("SetWindowPos for private cover failed; Win32=" + Marshal.GetLastWin32Error());
        var point = new POINT { X = r.Left + (r.Right - r.Left) / 2, Y = r.Top + (r.Bottom - r.Top) / 2 };
        onTop = WindowFromPoint(point) == cover;
        return cover;
    }
    static void RemoveCover(IntPtr cover) {
        if (cover != IntPtr.Zero) DestroyWindow(cover);
        if (!String.IsNullOrEmpty(CoverClassName)) {
            UnregisterClassW(CoverClassName, GetModuleHandleW(null)); CoverClassName = null;
        }
    }
    static bool WaitUntil(Func<bool> test, int milliseconds) {
        var until = DateTime.UtcNow.AddMilliseconds(milliseconds);
        while (DateTime.UtcNow < until) { if (test()) return true; Thread.Sleep(40); }
        return test();
    }
    static string[] ReadLines(string path) {
        for (int attempt = 0; attempt < 20; attempt++) {
            try { return File.ReadAllLines(path, Encoding.UTF8); }
            catch (IOException) { Thread.Sleep(25); }
            catch (UnauthorizedAccessException) { Thread.Sleep(25); }
        }
        return new string[0];
    }
    static string ReadText(string path) {
        return String.Join("\n", ReadLines(path));
    }

    public static string Run(string binary, string work, string hits, string capture, string ssh,
                             string menu, string targetKind, string targetName, string row, bool probeEscape, bool probeOcclusion,
                             bool captureWindow, bool sweepVisible, string typeText, int resizeWidth, int resizeHeight, int timeoutSec, string demoState) {
        var result = new StringBuilder();
        Exception failure = null;
        var worker = new Thread(delegate() {
            IntPtr desktop = IntPtr.Zero; PROCESS_INFORMATION proc = new PROCESS_INFORMATION();
            IntPtr cover = IntPtr.Zero;
            IntPtr originalDesktop = GetThreadDesktop(GetCurrentThreadId());
            bool started = false;
            try {
                string desktopName = "EmuterraVirtualInput_" + Guid.NewGuid().ToString("N");
                desktop = CreateDesktopW(desktopName, null, IntPtr.Zero, 0, DesktopAccess, IntPtr.Zero);
                if (desktop == IntPtr.Zero) throw new InvalidOperationException("CreateDesktopW failed; Win32=" + Marshal.GetLastWin32Error());
                WorkerDesktop = desktop;
                string args = "--ssh-config " + Quote(ssh) + " --capture-dir " + Quote(capture) + " --capture-hits " + Quote(hits);
                if (!String.IsNullOrEmpty(demoState)) args += " --demo-state " + Quote(demoState);
                var startup = new STARTUPINFO { cb = Marshal.SizeOf(typeof(STARTUPINFO)), lpDesktop = @"WinSta0\" + desktopName,
                    dwFlags = StartfUseShowWindow, wShowWindow = SwShowNoActivate };
                if (!CreateProcessW(binary, new StringBuilder(Quote(binary) + " " + args), IntPtr.Zero, IntPtr.Zero,
                                    false, CreateUnicodeEnvironment, IntPtr.Zero, work, ref startup, out proc))
                    throw new InvalidOperationException("CreateProcessW failed; Win32=" + Marshal.GetLastWin32Error());
                started = true;
                WorkerPid = proc.dwProcessId;
                result.AppendLine("private_desktop=" + desktopName);
                result.AppendLine("process_pid=" + proc.dwProcessId);
                IntPtr hwnd = IntPtr.Zero;
                bool ready = WaitUntil(delegate { hwnd = FindWindow(desktop, proc.dwProcessId); return hwnd != IntPtr.Zero && File.Exists(hits); }, timeoutSec * 1000);
                if (!ready) throw new TimeoutException("window or initial hit map did not appear within " + timeoutSec + " seconds");
                result.AppendLine("window_hwnd=" + hwnd);
                ParkWindowOnPrivateDesktop(hwnd);
                result.AppendLine("private_window_screen_origin=10000,10000");
                if (resizeWidth > 0 || resizeHeight > 0) {
                    if (resizeWidth < 320 || resizeHeight < 240) throw new ArgumentOutOfRangeException("resize", "requested client size must be at least 320x240");
                    RECT beforeSize = ClientRect(hwnd);
                    const uint SwpNoZOrder = 0x0004, SwpNoMove = 0x0002, SwpNoActivate = 0x0010;
                    if (!SetWindowPos(hwnd, IntPtr.Zero, 0, 0, resizeWidth, resizeHeight, SwpNoZOrder | SwpNoMove | SwpNoActivate))
                        throw new InvalidOperationException("SetWindowPos failed; Win32=" + Marshal.GetLastWin32Error());
                    if (!WaitUntil(delegate { RECT now = OuterRect(hwnd); return now.Right - now.Left == resizeWidth && now.Bottom - now.Top == resizeHeight; }, timeoutSec * 1000))
                        throw new TimeoutException("window outer size did not reach the requested resize");
                    RECT afterSize = ClientRect(hwnd);
                    result.AppendLine("client_resize=" + (beforeSize.Right - beforeSize.Left) + "x" + (beforeSize.Bottom - beforeSize.Top) + "->" + (afterSize.Right - afterSize.Left) + "x" + (afterSize.Bottom - afterSize.Top));
                    result.AppendLine("window_outer_size=" + resizeWidth + "x" + resizeHeight);
                    result.AppendLine("resize_flags=SWP_NOACTIVATE|SWP_NOMOVE|SWP_NOZORDER");
                }
                if (captureWindow) Capture(hwnd, Path.Combine(work, "00-window-before.png"), result);
                if (!String.IsNullOrEmpty(typeText)) {
                    bool posted = PostPlainText(hwnd, typeText);
                    result.AppendLine("plain_text_posted=" + posted);
                    result.AppendLine("plain_text_value=" + typeText);
                    if (captureWindow) {
                        string temp = Path.Combine(work, "typed-text-probe.png");
                        bool rendered = WaitUntil(delegate { Capture(hwnd, temp); return DifferentPixels(Path.Combine(work, "00-window-before.png"), temp) >= 500; }, Math.Min(timeoutSec * 1000, 5000));
                        File.Copy(temp, Path.Combine(work, "typed-text-after.png"), true);
                        result.AppendLine("plain_text_visible_change=" + rendered);
                    }
                    if (!posted) result.AppendLine("plain_text_limit=one or more characters require a modifier or are not supported by the current keyboard layout");
                }
                if (sweepVisible) {
                    if (!captureWindow) throw new InvalidOperationException("-SweepVisible requires -CaptureWindow");
                    SweepVisible(hwnd, proc.hProcess, work, hits, timeoutSec, result);
                } else {
                int cx = 0, cy = 0; string targetLine = null;
                string clickKind = String.IsNullOrWhiteSpace(targetName) ? "label" : targetKind;
                string clickName = String.IsNullOrWhiteSpace(targetName) ? menu : targetName;
                string beforeTargetState = State(hits);
                if (!WaitUntil(delegate { return TryTarget(hits, clickKind, clickName, out cx, out cy, out targetLine); }, timeoutSec * 1000))
                    throw new InvalidOperationException("hit map has no " + clickKind + " named '" + clickName + "'");
                if (probeOcclusion) {
                    if (captureWindow) Capture(hwnd, Path.Combine(work, "occlusion-before.png"));
                    bool coverWasTop;
                    cover = Cover(hwnd, out coverWasTop);
                    if (!coverWasTop) throw new InvalidOperationException("private cover window did not cover the target center");
                    result.AppendLine("private_cover_occluded_target=true");
                    if (captureWindow) Capture(hwnd, Path.Combine(work, "occlusion-covered.png"));
                    RemoveCover(cover); cover = IntPtr.Zero;
                    result.AppendLine("private_cover_removed=true");
                    if (captureWindow) {
                        string afterPath = Path.Combine(work, "occlusion-after.png");
                        Capture(hwnd, afterPath);
                        int changed = DifferentPixels(Path.Combine(work, "occlusion-before.png"), afterPath);
                        RECT frame = OuterRect(hwnd); int totalPixels = (frame.Right - frame.Left) * (frame.Bottom - frame.Top);
                        result.AppendLine("occlusion_compared_pixels=" + totalPixels);
                        result.AppendLine("occlusion_pixels_different_before_after=" + changed);
                        result.AppendLine("occlusion_fraction_different=" + (changed / (double)totalPixels).ToString("F6", System.Globalization.CultureInfo.InvariantCulture));
                    }
                }
                if (!Click(hwnd, cx, cy)) throw new InvalidOperationException("PostMessage failed for " + clickKind + " '" + clickName + "'");
                int menuWaitMs = String.IsNullOrWhiteSpace(targetName) ? timeoutSec * 1000 : Math.Min(timeoutSec * 1000, 1000);
                bool openedMenu = WaitUntil(delegate { return HasRows(hits); }, menuWaitMs);
                bool exited = WaitForSingleObject(proc.hProcess, 0) == 0;
                if (!openedMenu && !exited && String.IsNullOrWhiteSpace(targetName))
                    throw new TimeoutException("posted click did not open menu '" + menu + "' (no row targets appeared)");
                if (!String.IsNullOrWhiteSpace(targetName)) {
                    if (!openedMenu && !exited && !WaitUntil(delegate { return State(hits) != beforeTargetState; }, timeoutSec * 1000))
                        throw new TimeoutException("posted click on " + clickKind + " '" + clickName + "' did not change window state");
                    result.AppendLine("target_clicked=" + clickKind + ":" + clickName);
                    result.AppendLine("target_state_after=" + State(hits));
                    if (exited) result.AppendLine("target_window_exited=true");
                } else {
                    result.AppendLine("menu_open=" + menu);
                    result.AppendLine("menu_rows=" + RowCount(hits));
                    result.AppendLine("menu_row_names=" + RowNames(hits));
                }
                if (captureWindow && !exited) Capture(hwnd, Path.Combine(work, "01-target-after.png"), result);
                if (probeEscape && openedMenu) {
                    var elapsed = Stopwatch.StartNew();
                    if (!PressEscape(hwnd)) throw new InvalidOperationException("PostMessage failed for Escape");
                    if (!WaitUntil(delegate { return !HasRows(hits); }, timeoutSec * 1000))
                        throw new TimeoutException("posted WM_KEYDOWN/WM_KEYUP Escape did not close the menu");
                    elapsed.Stop();
                    result.AppendLine("escape_closed_menu=true");
                    result.AppendLine("escape_post_to_map_ms=" + elapsed.Elapsed.TotalMilliseconds.ToString("F3", System.Globalization.CultureInfo.InvariantCulture));
                    if (!WaitUntil(delegate { return TryTarget(hits, "label", menu, out cx, out cy, out targetLine); }, timeoutSec * 1000))
                        throw new TimeoutException("menu label did not return after Escape closed the menu");
                    if (!Click(hwnd, cx, cy)) throw new InvalidOperationException("PostMessage failed while reopening the menu");
                    if (!WaitUntil(delegate { return HasRows(hits); }, timeoutSec * 1000))
                        throw new TimeoutException("menu did not reopen after Escape probe");
                    result.AppendLine("keyboard_route=PostMessage(WM_KEYDOWN, WM_KEYUP)");
                }
                if (!String.IsNullOrWhiteSpace(row)) {
                    string before = State(hits);
                    if (!WaitUntil(delegate { return TryTarget(hits, "row", row, out cx, out cy, out targetLine) || TryTarget(hits, "context", row, out cx, out cy, out targetLine); }, timeoutSec * 1000))
                        throw new InvalidOperationException("open menu has no row named '" + row + "'");
                    if (!Click(hwnd, cx, cy)) throw new InvalidOperationException("PostMessage failed for menu row");
                    if (!WaitUntil(delegate { return State(hits) != before; }, timeoutSec * 1000))
                        throw new TimeoutException("posted click on row '" + row + "' did not change the window state line");
                    result.AppendLine("row_clicked=" + row);
                    result.AppendLine("state_after_row=" + State(hits));
                    if (captureWindow) Capture(hwnd, Path.Combine(work, "02-row-after.png"), result);
                    string typeAfter = Environment.GetEnvironmentVariable("EMUTERRA_NVI_TYPE_AFTER");
                    if (!String.IsNullOrEmpty(typeAfter)) {
                        string[] steps = typeAfter.Split('|');
                        for (int n = 0; n < steps.Length; n++) {
                            string step = steps[n];
                            int i = 0;
                            while (i < step.Length) {
                                if (step[i] == '{') {
                                    int close = step.IndexOf('}', i);
                                    string name = step.Substring(i + 1, close - i - 1);
                                    if (name.StartsWith("HOVER:")) {
                                        string[] hparts = name.Split(new[] { ':' }, 3);
                                        int hx = 0, hy = 0; string hline = null;
                                        if (!WaitUntil(delegate { return TryTarget(hits, hparts[1], hparts[2], out hx, out hy, out hline); }, timeoutSec * 1000))
                                            throw new InvalidOperationException("hit map has no " + hparts[1] + " named '" + hparts[2] + "'");
                                        if (!Hover(hwnd, hx, hy)) throw new InvalidOperationException("PostMessage failed for " + name);
                                        i = close + 1;
                                        System.Threading.Thread.Sleep(400);
                                        continue;
                                    }
                                    if (name.StartsWith("CLICK:") || name.StartsWith("RCLICK:")) {
                                        RightNext = name.StartsWith("RCLICK:");
                                        string[] parts = name.Split(new[] { ':' }, 3);
                                        int kx = 0, ky = 0; string kline = null;
                                        if (!WaitUntil(delegate { return TryTarget(hits, parts[1], parts[2], out kx, out ky, out kline); }, timeoutSec * 1000))
                                            throw new InvalidOperationException("hit map has no " + parts[1] + " named '" + parts[2] + "'");
                                        if (!Click(hwnd, kx, ky)) throw new InvalidOperationException("PostMessage failed for " + name);
                                        i = close + 1;
                                        System.Threading.Thread.Sleep(400);
                                        continue;
                                    }
                                    uint vk = name == "LEFT" ? 0x25u : name == "RIGHT" ? 0x27u : name == "HOME" ? 0x24u : name == "END" ? 0x23u : name == "ESC" ? 0x1bu : name == "ENTER" ? 0x0du : name == "DOWN" ? 0x28u : name == "UP" ? 0x26u : 0u;
                                    if (vk == 0 || !PostPlainKey(hwnd, vk)) throw new InvalidOperationException("cannot post key " + name);
                                    i = close + 1;
                                    System.Threading.Thread.Sleep(120);
                                } else {
                                    short mapped = VkKeyScanW(step[i]);
                                    if (mapped == -1) throw new InvalidOperationException("cannot post character " + step[i]);
                                    uint cvk = (uint)(mapped & 0xff);
                                    uint cscan = MapVirtualKeyW(cvk, 0);
                                    PostMessageW(hwnd, WmKeyDown, (IntPtr)cvk, (IntPtr)(1u | (cscan << 16)));
                                    PostMessageW(hwnd, 0x0102u, (IntPtr)step[i], (IntPtr)(1u | (cscan << 16)));
                                    PostMessageW(hwnd, WmKeyUp, (IntPtr)cvk, (IntPtr)(0xc0000001u | (cscan << 16)));
                                    i++;
                                    System.Threading.Thread.Sleep(120);
                                }
                            }
                            System.Threading.Thread.Sleep(900);
                            if (captureWindow) Capture(hwnd, Path.Combine(work, "03-typed-" + n + ".png"), result);
                            result.AppendLine("typed_step_" + n + "=" + step);
                        }
                    }
                }
                result.AppendLine("route=PostMessage(WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP)");
                }
                IntPtr privateForeground = PrivateForeground(desktop);
                bool oursIsForeground = privateForeground != IntPtr.Zero && BelongsToProcess(privateForeground, proc.dwProcessId);
                if (oursIsForeground) throw new InvalidOperationException("the driven window became the foreground window; the driver must never activate it");
                result.AppendLine("private_desktop_foreground=" + (privateForeground == IntPtr.Zero ? "none" : "not_ours"));
                result.AppendLine("driven_window_never_foreground=true");
            } catch (Exception ex) { failure = ex; }
            finally {
                if (cover != IntPtr.Zero || !String.IsNullOrEmpty(CoverClassName)) RemoveCover(cover);
                if (started) {
                    TerminateProcess(proc.hProcess, 0);
                    uint stopped = WaitForSingleObject(proc.hProcess, 10000);
                    result.AppendLine("test_process_stopped=" + (stopped == 0));
                    CloseHandle(proc.hThread); CloseHandle(proc.hProcess);
                }
                if (desktop != IntPtr.Zero) {
                    if (!SetThreadDesktop(originalDesktop)) result.AppendLine("desktop_thread_restore=false;win32=" + Marshal.GetLastWin32Error());
                    else result.AppendLine("private_desktop_closed=" + CloseDesktop(desktop));
                }
            }
        });
        worker.IsBackground = true;
        worker.Start();
        worker.Join();
        if (failure != null) throw new InvalidOperationException(failure.Message, failure);
        return result.ToString();
    }
    public static void ResetTraces() {
        string ignored; while (TargetTrace.TryDequeue(out ignored)) { }
        while (PostTrace.TryDequeue(out ignored)) { }
    }
    public static string InputTimeline() {
        return "target_screen_points=" + String.Join(";", TargetTrace.ToArray()) + Environment.NewLine +
               "post_ticks=" + String.Join(";", PostTrace.ToArray());
    }
    static IntPtr PrivateForeground(IntPtr desktop) {
        IntPtr answer = new IntPtr(-1);
        var probe = new Thread(delegate() {
            if (!SetThreadDesktop(desktop)) return;
            answer = GetForegroundWindow();
        });
        probe.IsBackground = true;
        probe.Start();
        probe.Join(5000);
        return answer;
    }
    static bool BelongsToProcess(IntPtr hwnd, int pid) {
        int ownerPid; GetWindowThreadProcessId(hwnd, out ownerPid);
        return ownerPid == pid;
    }
    static void Capture(IntPtr hwnd, string path, StringBuilder result = null) {
        WinitWindowInfo[] windows = WinitWindows.ListOnHandle(WorkerDesktop, WorkerPid);
        var owners = new List<WinitWindowInfo>(); var dialogs = new List<WinitWindowInfo>();
        foreach (var w in windows) { if (w.role == "dialog") dialogs.Add(w); else owners.Add(w); }
        if (dialogs.Count > 1) throw new InvalidOperationException(dialogs.Count + " dialog windows are open; the panel picture is ambiguous");
        WinitWindowInfo panel = null; WinitWindowInfo ownerWin = null;
        if (dialogs.Count == 1) {
            panel = dialogs[0];
            foreach (var w in owners) if (w.hwnd == panel.owner) { ownerWin = w; break; }
            if (ownerWin == null && owners.Count > 0) ownerWin = owners[0];
        } else {
            foreach (var w in owners) if (w.hwnd == hwnd.ToInt64()) { panel = w; break; }
            if (panel == null && owners.Count > 0) {
                panel = owners[0];
                foreach (var w in owners) if ((long)w.rect.width * w.rect.height > (long)panel.rect.width * panel.rect.height) panel = w;
            }
            ownerWin = panel;
        }
        if (panel == null) throw new InvalidOperationException("no visible Window Class window for pid " + WorkerPid);
        WinitCapture capture = WinitWindows.CaptureWindow(new IntPtr(panel.hwnd), path, 2);
        if (capture.error != null || !capture.printWindowOk)
            throw new InvalidOperationException("capture of " + capture.role + " hwnd=" + capture.hwnd + " failed: " + (capture.error ?? "PrintWindow failed"));
        if (result != null) result.AppendLine("capture_panel_role=" + capture.role + " panel_hwnd=" + capture.hwnd + " panel_size=" + capture.width + "x" + capture.height + " panel_distinct_colors=" + capture.distinctColors);
        if (dialogs.Count == 1 && ownerWin != null) {
            string ownerPath = Path.Combine(Path.GetDirectoryName(path), Path.GetFileNameWithoutExtension(path) + "-owner" + Path.GetExtension(path));
            WinitCapture ownerCapture = WinitWindows.CaptureWindow(new IntPtr(ownerWin.hwnd), ownerPath, 2);
            if (ownerCapture.error != null || !ownerCapture.printWindowOk)
                throw new InvalidOperationException("capture of owner hwnd=" + ownerCapture.hwnd + " failed: " + (ownerCapture.error ?? "PrintWindow failed"));
            if (result != null) result.AppendLine("owner_saved=" + ownerPath + " owner_size=" + ownerCapture.width + "x" + ownerCapture.height + " owner_distinct_colors=" + ownerCapture.distinctColors);
        }
    }
    static int DifferentPixels(string first, string second) {
        using (var a = new Bitmap(first)) using (var b = new Bitmap(second)) {
            if (a.Width != b.Width || a.Height != b.Height) return Math.Max(a.Width * a.Height, b.Width * b.Height);
            using (var aa = new Bitmap(a.Width, a.Height, PixelFormat.Format32bppArgb))
            using (var bb = new Bitmap(b.Width, b.Height, PixelFormat.Format32bppArgb)) {
                using (var ga = Graphics.FromImage(aa)) ga.DrawImageUnscaled(a, 0, 0);
                using (var gb = Graphics.FromImage(bb)) gb.DrawImageUnscaled(b, 0, 0);
                var rect = new Rectangle(0, 0, a.Width, a.Height);
                BitmapData da = aa.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                BitmapData db = bb.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                try {
                    int bytes = Math.Abs(da.Stride) * a.Height; byte[] ba = new byte[bytes], ab = new byte[bytes];
                    Marshal.Copy(da.Scan0, ba, 0, bytes); Marshal.Copy(db.Scan0, ab, 0, bytes);
                    int differences = 0;
                    for (int y = 0; y < a.Height; y++) for (int x = 0; x < a.Width; x++) {
                        int p = y * da.Stride + x * 4;
                        if (ba[p] != ab[p] || ba[p + 1] != ab[p + 1] || ba[p + 2] != ab[p + 2] || ba[p + 3] != ab[p + 3]) differences++;
                    }
                    return differences;
                } finally { aa.UnlockBits(da); bb.UnlockBits(db); }
            }
        }
    }
    static string SafePart(string value) { return Regex.Replace(value, @"[^A-Za-z0-9_-]+", "_").Trim('_'); }
    static string ActionCapture(IntPtr hwnd, string work, int index, string kind, string name, string edge) {
        string path = Path.Combine(work, String.Format("sweep-{0:D3}-{1}-{2}-{3}.png", index, SafePart(kind), SafePart(name), edge));
        Capture(hwnd, path); return path;
    }
    static bool EscapeModal(IntPtr hwnd, string hits) {
        string state = State(hits);
        var modal = Regex.Match(state, @"(?:^| )modal=([^ ]*)");
        if (!modal.Success || String.IsNullOrEmpty(modal.Groups[1].Value)) return true;
        if (!PressEscape(hwnd)) return false;
        return WaitUntil(delegate { var now = Regex.Match(State(hits), @"(?:^| )modal=([^ ]*)"); return !now.Success || String.IsNullOrEmpty(now.Groups[1].Value); }, 3000);
    }
    static void DismissOverlaysByClick(IntPtr hwnd, string hits, int timeoutSec, StringBuilder result) {
        string state = State(hits);
        var modal = Regex.Match(state, @"(?:^| )modal=([^ ]*)");
        if (modal.Success && !String.IsNullOrEmpty(modal.Groups[1].Value)) {
            int x = 0, y = 0; string line = null; bool clicked = false;
            foreach (string candidate in new[] { "cancel", "close" }) {
                if (TryTarget(hits, "modal", candidate, out x, out y, out line) || TryTarget(hits, "modalclose", candidate, out x, out y, out line)) {
                    clicked = Click(hwnd, x, y); break;
                }
            }
            if (!clicked) { result.AppendLine("SWEEP_FAILURE=overlay:" + modal.Groups[1].Value + ":no-mouse-close-target"); return; }
            WaitUntil(delegate { var now = Regex.Match(State(hits), @"(?:^| )modal=([^ ]*)"); return !now.Success || String.IsNullOrEmpty(now.Groups[1].Value); }, timeoutSec * 1000);
        }
        RECT client = ClientRect(hwnd);
        int safeX = Math.Max(1, client.Right - 4), safeY = Math.Max(1, client.Bottom - 4);
        Click(hwnd, safeX, safeY);
        WaitUntil(delegate { return !HasRows(hits); }, Math.Min(timeoutSec * 1000, 1000));
    }
    static void SweepVisible(IntPtr hwnd, IntPtr process, string work, string hits, int timeoutSec, StringBuilder result) {
        int index = 0, failures = 0;
        string[] kinds = new[] { "tab", "tabclose", "newtab", "label", "button", "side" };
        var initialTargets = new Dictionary<string, string[]>();
        foreach (string targetKind in kinds) initialTargets[targetKind] = TargetNames(hits, targetKind);
        foreach (string kind in kinds) {
            string[] names = initialTargets[kind];
            foreach (string name in names) {
                DismissOverlaysByClick(hwnd, hits, timeoutSec, result);
                if (kind == "button" && name == "Tunnels" && Regex.IsMatch(State(hits), @"(?:^| )side=Tools(?: |$)")) {
                    int sx = 0, sy = 0; string sideLine = null;
                    if (TryTarget(hits, "side", "Sessions", out sx, out sy, out sideLine) && Click(hwnd, sx, sy)) {
                        WaitUntil(delegate { return Regex.IsMatch(State(hits), @"(?:^| )side=Sessions(?: |$)"); }, timeoutSec * 1000);
                        result.AppendLine("SWEEP_SETUP=side:Sessions before button:Tunnels");
                    }
                }
                index++; string before = State(hits); string beforeMap = ReadText(hits); int x = 0, y = 0; string line = null;
                if (!WaitUntil(delegate { return TryTarget(hits, kind, name, out x, out y, out line); }, timeoutSec * 1000)) {
                    result.AppendLine("SWEEP_FAILURE=" + kind + ":" + name + ":target-disappeared"); failures++; continue;
                }
                string beforeImage = ActionCapture(hwnd, work, index, kind, name, "before");
                if (!Click(hwnd, x, y)) { result.AppendLine("SWEEP_FAILURE=" + kind + ":" + name + ":post-failed"); failures++; continue; }
                bool menu = kind == "label" && WaitUntil(delegate { return HasRows(hits); }, Math.Min(timeoutSec * 1000, 1000));
                bool exited = WaitForSingleObject(process, 0) == 0;
                if (!menu && !exited) WaitUntil(delegate { return State(hits) != before || ReadText(hits) != beforeMap; }, timeoutSec * 1000);
                string afterImage = null;
                if (!exited) afterImage = ActionCapture(hwnd, work, index, kind, name, "after");
                int pixelChanges = afterImage == null ? 0 : DifferentPixels(beforeImage, afterImage);
                bool changed = exited || State(hits) != before || ReadText(hits) != beforeMap || pixelChanges >= 5000;
                if (!changed) {
                    result.AppendLine("SWEEP_FAILURE=" + kind + ":" + name + ":state-unchanged"); failures++;
                }
                else {
                    result.AppendLine("SWEEP_PASS=" + kind + ":" + name + ":state=" + State(hits) + ":pixels_changed=" + pixelChanges);
                    if (menu) {
                        string[] rows = TargetNames(hits, "row");
                        result.AppendLine("SWEEP_MENU_ROWS=" + name + ":" + String.Join(" | ", rows));
                        foreach (string row in rows) {
                            index++; string rowBefore = State(hits); string rowBeforeMap = ReadText(hits); int rx = 0, ry = 0; string rowLine = null;
                            if (!TryTarget(hits, "row", row, out rx, out ry, out rowLine)) { result.AppendLine("SWEEP_FAILURE=row:" + row + ":target-disappeared"); failures++; continue; }
                            string rowBeforeImage = ActionCapture(hwnd, work, index, "row", name + "_" + row, "before");
                            if (!Click(hwnd, rx, ry)) { result.AppendLine("SWEEP_FAILURE=row:" + row + ":post-failed"); failures++; continue; }
                            if (WaitForSingleObject(process, 0) != 0) WaitUntil(delegate { return State(hits) != rowBefore || ReadText(hits) != rowBeforeMap; }, timeoutSec * 1000);
                            bool rowChanged = WaitForSingleObject(process, 0) == 0 || State(hits) != rowBefore || ReadText(hits) != rowBeforeMap;
                            string rowAfterImage = null;
                            if (WaitForSingleObject(process, 0) != 0) {
                                WaitUntil(delegate { return !HasRows(hits); }, timeoutSec * 1000);
                                rowAfterImage = ActionCapture(hwnd, work, index, "row", name + "_" + row, "after");
                                if (!rowChanged && DifferentPixels(rowBeforeImage, rowAfterImage) >= 5000) rowChanged = true;
                                DismissOverlaysByClick(hwnd, hits, timeoutSec, result);
                                if (kind == "label") {
                                    if (TryTarget(hits, "label", name, out x, out y, out line)) {
                                        string reset = State(hits); Click(hwnd, x, y);
                                        if (!WaitUntil(delegate { return HasRows(hits) && State(hits) != reset; }, timeoutSec * 1000)) {
                                            result.AppendLine("SWEEP_FAILURE=label:" + name + ":reopen-failed"); failures++;
                                        }
                                    }
                                }
                            }
                            if (rowChanged) result.AppendLine("SWEEP_PASS=row:" + name + "/" + row + ":state=" + State(hits) + ":pixels_changed=" + (rowAfterImage == null ? 0 : DifferentPixels(rowBeforeImage, rowAfterImage)));
                            else { result.AppendLine("SWEEP_FAILURE=row:" + name + "/" + row + ":state-unchanged"); failures++; }
                        }
                        if (WaitForSingleObject(process, 0) == 0) break;
                    } else {
                        DismissOverlaysByClick(hwnd, hits, timeoutSec, result);
                    }
                }
                if (WaitForSingleObject(process, 0) == 0) break;
            }
            if (WaitForSingleObject(process, 0) == 0) break;
        }
        result.AppendLine("sweep_actions=" + index);
        result.AppendLine("sweep_failures=" + failures);
    }
    public static bool TargetsAreOnThePrivateDesktop() {
        string[] targets = TargetTrace.ToArray();
        foreach (string target in targets) {
            string[] xy = target.Split(','); int x, y;
            if (xy.Length == 2 && Int32.TryParse(xy[0], out x) && Int32.TryParse(xy[1], out y) && x >= 10000 && y >= 10000) continue;
            return false;
        }
        return true;
    }
}
'@
Add-Type -AssemblyName System.Drawing
$sharedWindows = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'lib\winit-windows.cs') -Raw
$sharedBody = [regex]::Replace($sharedWindows, '(?m)^using [^;]+;\s*$', '')
$nativeBody = [regex]::Replace($native, '(?m)^using [^;]+;\s*$', '')
$usings = "using System;`nusing System.Collections.Concurrent;`nusing System.Collections.Generic;`nusing System.Diagnostics;`nusing System.Drawing;`nusing System.Drawing.Imaging;`nusing System.IO;`nusing System.Runtime.InteropServices;`nusing System.Text;`nusing System.Text.RegularExpressions;`nusing System.Threading;`n"
Add-Type -TypeDefinition ($usings + $sharedBody + "`n" + $nativeBody) -Language CSharp -ReferencedAssemblies ([System.Drawing.Bitmap].Assembly.Location)

$null = [EmuterraVirtualInput]::ResetTraces()
$runFailure = $null
try {
  $result = [EmuterraVirtualInput]::Run($BinaryPath, $RunDirectory, $hits, $capture, $sshConfig, $Menu, $TargetKind, $TargetName, $Row, [bool]$ProbeEscape, [bool]$ProbeOcclusion, [bool]$CaptureWindow, [bool]$SweepVisible, $TypeText, $ResizeWidth, $ResizeHeight, $TimeoutSec, $DemoState)
} catch { $runFailure = $_ }
if ($result) { $result }
Write-Output ([EmuterraVirtualInput]::InputTimeline())
if ($runFailure) { throw $runFailure }
if ($result.IndexOf('test_process_stopped=True', [StringComparison]::OrdinalIgnoreCase) -lt 0) { throw 'test process was not confirmed stopped' }
if ($result.IndexOf('private_desktop_closed=True', [StringComparison]::OrdinalIgnoreCase) -lt 0) { throw 'private desktop cleanup was not confirmed' }
if (-not [EmuterraVirtualInput]::TargetsAreOnThePrivateDesktop()) { throw 'a posted target point was not on the private desktop' }
Write-Output 'targets_on_private_desktop=true'
if ($SweepVisible -and $result.Contains('SWEEP_FAILURE=')) { throw 'visible control sweep has failures; see SWEEP_FAILURE lines above' }
Write-Output 'result=PASS'
