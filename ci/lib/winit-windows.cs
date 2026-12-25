// Lists and photographs the windows of a winit process on a private desktop.
// Compiled by ci/win-app-windows.ps1.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public class WinitRect
{
    public int x { get; set; }
    public int y { get; set; }
    public int width { get; set; }
    public int height { get; set; }
}

public class WinitWindowInfo
{
    public long hwnd { get; set; }
    public int pid { get; set; }
    public string windowClass { get; set; }
    public string title { get; set; }
    public WinitRect rect { get; set; }
    public bool enabled { get; set; }
    // GetWindow(hwnd, GW_OWNER); 0 when the window has no owner.
    public long owner { get; set; }
    public bool visible { get; set; }
    public bool iconic { get; set; }
    // "owner" when the window has no owner; "dialog" when GW_OWNER is set.
    public string role { get; set; }
}

public class WinitCapture
{
    public long hwnd { get; set; }
    public string role { get; set; }
    public string title { get; set; }
    public string path { get; set; }
    public int width { get; set; }
    public int height { get; set; }
    public long bytes { get; set; }
    public int distinctColors { get; set; }
    public bool printWindowOk { get; set; }
    public string error { get; set; }
}

public static class WinitWindows
{
    [StructLayout(LayoutKind.Sequential)]
    struct RECT { public int Left, Top, Right, Bottom; }

    delegate bool EnumProc(IntPtr hwnd, IntPtr data);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr OpenDesktopW(string name, uint flags, bool inherit, uint access);
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("kernel32.dll")]
    static extern uint GetCurrentThreadId();
    [DllImport("user32.dll", SetLastError = true)]
    static extern IntPtr GetThreadDesktop(uint threadId);
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool EnumDesktopWindows(IntPtr desktop, EnumProc callback, IntPtr data);
    [DllImport("user32.dll")]
    static extern int GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")]
    static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")]
    static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll")]
    static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")]
    static extern IntPtr GetWindow(IntPtr hwnd, uint command);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);

    const uint GW_OWNER = 4;
    const uint DesktopAccess = 0x0001 | 0x0002 | 0x0040 | 0x0080;

    static string ClassOf(IntPtr hwnd)
    {
        var text = new StringBuilder(256);
        GetClassNameW(hwnd, text, text.Capacity);
        return text.ToString();
    }

    static string TitleOf(IntPtr hwnd)
    {
        var text = new StringBuilder(1024);
        GetWindowTextW(hwnd, text, text.Capacity);
        return text.ToString();
    }

    static string RoleOf(IntPtr hwnd)
    {
        return GetWindow(hwnd, GW_OWNER) != IntPtr.Zero ? "dialog" : "owner";
    }

    static IntPtr DesktopOrCurrent(IntPtr desktop)
    {
        return desktop != IntPtr.Zero ? desktop : GetThreadDesktop(GetCurrentThreadId());
    }

    // Enumerate the visible top-level windows of `pid` whose class is winit's
    // "Window Class". The caller must already be bound to `desktop` if that
    // matters; EnumDesktopWindows itself takes the handle.
    public static WinitWindowInfo[] ListOnHandle(IntPtr desktop, int pid)
    {
        var found = new List<WinitWindowInfo>();
        EnumProc callback = delegate (IntPtr hwnd, IntPtr unused)
        {
            int ownerPid;
            GetWindowThreadProcessId(hwnd, out ownerPid);
            if (ownerPid != pid || !IsWindowVisible(hwnd)) return true;
            if (ClassOf(hwnd) != "Window Class") return true;
            RECT rect;
            GetWindowRect(hwnd, out rect);
            long owner = GetWindow(hwnd, GW_OWNER).ToInt64();
            found.Add(new WinitWindowInfo
            {
                hwnd = hwnd.ToInt64(),
                pid = ownerPid,
                windowClass = "Window Class",
                title = TitleOf(hwnd),
                rect = new WinitRect
                {
                    x = rect.Left,
                    y = rect.Top,
                    width = rect.Right - rect.Left,
                    height = rect.Bottom - rect.Top
                },
                enabled = IsWindowEnabled(hwnd),
                owner = owner,
                visible = true,
                iconic = IsIconic(hwnd),
                role = owner != 0 ? "dialog" : "owner"
            });
            return true;
        };
        EnumDesktopWindows(DesktopOrCurrent(desktop), callback, IntPtr.Zero);
        // Stable order: owner windows first, then dialogs, each by HWND.
        found.Sort(delegate (WinitWindowInfo a, WinitWindowInfo b)
        {
            int byRole = String.CompareOrdinal(a.role == "owner" ? "0" : "1", b.role == "owner" ? "0" : "1");
            if (byRole != 0) return byRole;
            return a.hwnd.CompareTo(b.hwnd);
        });
        return found.ToArray();
    }

    // Open `desktopName` (or use the current desktop when empty) on a thread
    // bound to it: a thread that has already created a window cannot switch
    // desktops, and a fresh thread can.
    static T OnDesktop<T>(string desktopName, Func<IntPtr, T> work)
    {
        if (String.IsNullOrEmpty(desktopName)) return work(IntPtr.Zero);
        T result = default(T);
        Exception failure = null;
        var worker = new Thread(delegate ()
        {
            IntPtr desktop = IntPtr.Zero;
            try
            {
                desktop = OpenDesktopW(desktopName, 0, false, DesktopAccess);
                if (desktop == IntPtr.Zero)
                    throw new InvalidOperationException("OpenDesktopW failed for " + desktopName + ": " + Marshal.GetLastWin32Error());
                if (!SetThreadDesktop(desktop))
                    throw new InvalidOperationException("SetThreadDesktop failed for " + desktopName + ": " + Marshal.GetLastWin32Error());
                result = work(desktop);
            }
            catch (Exception error) { failure = error; }
            finally { if (desktop != IntPtr.Zero) CloseDesktop(desktop); }
        });
        worker.IsBackground = true;
        worker.Start();
        worker.Join();
        if (failure != null) throw failure;
        return result;
    }

    public static WinitWindowInfo[] ListOnDesktop(string desktopName, int pid)
    {
        return OnDesktop(desktopName, delegate (IntPtr desktop) { return ListOnHandle(desktop, pid); });
    }

    // Photograph one window with PrintWindow(PW_RENDERFULLCONTENT). A picture
    // with fewer than `minColors` distinct sampled colours is a flat picture
    // (nothing was rendered) and is not written.
    public static WinitCapture CaptureWindow(IntPtr hwnd, string path, int minColors)
    {
        var capture = new WinitCapture
        {
            hwnd = hwnd.ToInt64(),
            role = RoleOf(hwnd),
            title = TitleOf(hwnd),
            path = path
        };
        RECT rect;
        if (!GetWindowRect(hwnd, out rect))
        {
            capture.error = "GetWindowRect failed; Win32=" + Marshal.GetLastWin32Error();
            return capture;
        }
        int width = rect.Right - rect.Left;
        int height = rect.Bottom - rect.Top;
        capture.width = width;
        capture.height = height;
        if (width <= 0 || height <= 0)
        {
            capture.error = "the window has an empty frame: " + width + "x" + height;
            return capture;
        }
        using (var bitmap = new Bitmap(width, height, PixelFormat.Format32bppArgb))
        using (var graphics = Graphics.FromImage(bitmap))
        {
            IntPtr hdc = graphics.GetHdc();
            try { capture.printWindowOk = PrintWindow(hwnd, hdc, 2); }
            finally { graphics.ReleaseHdc(hdc); }
            if (!capture.printWindowOk)
            {
                capture.error = "PrintWindow(2) failed; Win32=" + Marshal.GetLastWin32Error();
                return capture;
            }
            var seen = new HashSet<int>();
            for (int y = 0; y < height; y += 7)
                for (int x = 0; x < width; x += 7)
                    seen.Add(bitmap.GetPixel(x, y).ToArgb());
            capture.distinctColors = seen.Count;
            if (capture.distinctColors < Math.Max(2, minColors))
            {
                capture.error = "flat picture: " + capture.distinctColors + " distinct colour(s)";
                try { if (File.Exists(path)) File.Delete(path); } catch { }
                return capture;
            }
            string directory = Path.GetDirectoryName(path);
            if (!String.IsNullOrEmpty(directory) && !Directory.Exists(directory))
                Directory.CreateDirectory(directory);
            bitmap.Save(path, ImageFormat.Png);
            capture.bytes = new FileInfo(path).Length;
        }
        return capture;
    }

    public static WinitCapture CaptureOnDesktop(string desktopName, long hwnd, string path, int minColors)
    {
        return OnDesktop(desktopName, delegate (IntPtr desktop)
        {
            return CaptureWindow(new IntPtr(hwnd), path, minColors);
        });
    }

    public static bool RaiseWindowOnDesktop(string desktopName, long hwnd)
    {
        return OnDesktop(desktopName, delegate (IntPtr desktop)
        {
            // HWND_TOPMOST, SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE: top of the
            // private desktop without touching the foreground.
            return SetWindowPos(new IntPtr(hwnd), new IntPtr(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
        });
    }

    [DllImport("user32.dll", SetLastError = true)]
    static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
}
