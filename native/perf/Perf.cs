// Screen sampling for ELIV's measurements: cold start (window, launch flash, data on screen) and keypress-to-glyph
// latency. Reads composed screen pixels with GDI, so it measures what is visible on screen, for any app: the Tauri
// build, the native spike and Windows Terminal alike. Loaded by coldstart.ps1 and latency.ps1 through Add-Type.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace ElivPerf
{
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X, Y; }

    [StructLayout(LayoutKind.Sequential)]
    public struct BITMAPINFOHEADER
    {
        public uint biSize; public int biWidth, biHeight; public ushort biPlanes, biBitCount;
        public uint biCompression, biSizeImage; public int biXPelsPerMeter, biYPelsPerMeter;
        public uint biClrUsed, biClrImportant;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT { public ushort wVk, wScan; public uint dwFlags, time; public IntPtr dwExtraInfo; }

    [StructLayout(LayoutKind.Sequential)]
    public struct MOUSEINPUT { public int dx, dy; public uint mouseData, dwFlags, time; public IntPtr dwExtraInfo; }

    [StructLayout(LayoutKind.Explicit)]
    public struct InputUnion { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }

    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT { public uint type; public InputUnion u; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct MONITORINFOEX
    {
        public int cbSize; public RECT rcMonitor, rcWork; public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct DEVMODE
    {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmDeviceName;
        public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
        public int dmFields, dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput;
        public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmFormName;
        public short dmLogPixels;
        public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
        public int dmICMMethod, dmICMIntent, dmMediaType, dmDitherType, dmReserved1, dmReserved2;
        public int dmPanningWidth, dmPanningHeight;
    }

    public static class Native
    {
        public delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
        [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
        [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out RECT r);
        [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref POINT p);
        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
        [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
        [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
        [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
        [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint code, uint mapType);
        [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool GetMonitorInfo(IntPtr mon, ref MONITORINFOEX info);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool EnumDisplaySettings(string device, int mode, ref DEVMODE dm);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("gdi32.dll")] public static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] public static extern IntPtr CreateDIBSection(IntPtr dc, ref BITMAPINFOHEADER bi, uint usage, out IntPtr bits, IntPtr section, uint offset);
        [DllImport("gdi32.dll")] public static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
        [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr dst, int x, int y, int w, int h, IntPtr src, int sx, int sy, uint rop);
        [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr obj);
        [DllImport("gdi32.dll")] public static extern bool DeleteDC(IntPtr dc);

        public static readonly IntPtr PerMonitorAwareV2 = new IntPtr(-4);
        public static readonly IntPtr Topmost = new IntPtr(-1);
        public static readonly IntPtr NoTopmost = new IntPtr(-2);
        public const uint SwpNoSize = 0x1, SwpNoMove = 0x2, SwpNoActivate = 0x10;
    }

    /// <summary>One screen region, copied out of the composed desktop with BitBlt.</summary>
    public sealed class Grabber : IDisposable
    {
        public readonly int W, H;
        public readonly byte[] Pixels;
        readonly IntPtr screenDc, memDc, bitmap, previous, bits;

        public Grabber(int w, int h)
        {
            W = Math.Max(1, w); H = Math.Max(1, h);
            screenDc = Native.GetDC(IntPtr.Zero);
            memDc = Native.CreateCompatibleDC(screenDc);
            var bi = new BITMAPINFOHEADER { biSize = 40, biWidth = W, biHeight = -H, biPlanes = 1, biBitCount = 32 };
            bitmap = Native.CreateDIBSection(screenDc, ref bi, 0, out bits, IntPtr.Zero, 0);
            previous = Native.SelectObject(memDc, bitmap);
            Pixels = new byte[W * H * 4];
        }

        public void Grab(int x, int y)
        {
            Native.BitBlt(memDc, 0, 0, W, H, screenDc, x, y, 0x00CC0020);
            Marshal.Copy(bits, Pixels, 0, Pixels.Length);
        }

        public ulong Hash()
        {
            ulong h = 1469598103934665603UL;
            for (int i = 0; i < Pixels.Length; i += 4)
            {
                h = (h ^ Pixels[i]) * 1099511628211UL;
                h = (h ^ Pixels[i + 1]) * 1099511628211UL;
                h = (h ^ Pixels[i + 2]) * 1099511628211UL;
            }
            return h;
        }

        static int Luma(byte[] p, int i) => (p[i + 2] * 299 + p[i + 1] * 587 + p[i] * 114) / 1000;

        /// <summary>Share of pixels in a sub-region that stand out from its most common shade: text, marks, rows.</summary>
        public double InkFraction(int x, int y, int w, int h, int contrast = 48)
        {
            var hist = new int[256];
            for (int row = y; row < y + h; row++)
                for (int col = x; col < x + w; col++) hist[Luma(Pixels, (row * W + col) * 4)]++;
            int ground = 0;
            for (int l = 1; l < 256; l++) if (hist[l] > hist[ground]) ground = l;
            int ink = 0;
            for (int l = 0; l < 256; l++) if (Math.Abs(l - ground) > contrast) ink += hist[l];
            return ink / (double)(w * h);
        }

        /// <summary>A sub-region is white (a bright unthemed frame), black (nothing drawn), or themed.</summary>
        public string Classify(int x, int y, int w, int h)
        {
            long sum = 0; int max = 0;
            for (int row = y; row < y + h; row++)
                for (int col = x; col < x + w; col++)
                {
                    int i = (row * W + col) * 4;
                    sum += Luma(Pixels, i);
                    max = Math.Max(max, Math.Max(Pixels[i], Math.Max(Pixels[i + 1], Pixels[i + 2])));
                }
            double mean = sum / (double)(w * h);
            if (mean > 220) return "white";
            if (max < 6) return "black";
            return "themed";
        }

        public void SaveBmp(string path, int x, int y, int w, int h)
        {
            using var f = new BinaryWriter(File.Create(path));
            f.Write((ushort)0x4D42); f.Write(54 + w * h * 4); f.Write(0); f.Write(54);
            f.Write(40); f.Write(w); f.Write(-h); f.Write((ushort)1); f.Write((ushort)32);
            f.Write(0); f.Write(w * h * 4); f.Write(2835); f.Write(2835); f.Write(0); f.Write(0);
            for (int row = y; row < y + h; row++) f.Write(Pixels, (row * W + x) * 4, w * 4);
        }

        public void SaveBmp(string path) => SaveBmp(path, 0, 0, W, H);

        public void Dispose()
        {
            Native.SelectObject(memDc, previous);
            Native.DeleteObject(bitmap);
            Native.DeleteDC(memDc);
            Native.ReleaseDC(IntPtr.Zero, screenDc);
        }
    }

    public static class Probe
    {
        static readonly double TickMs = 1000.0 / Stopwatch.Frequency;

        public static IntPtr FindWindowForPid(int pid)
        {
            IntPtr best = IntPtr.Zero; long bestArea = 0;
            Native.EnumWindows((hwnd, _) =>
            {
                Native.GetWindowThreadProcessId(hwnd, out uint owner);
                if (owner != pid || !Native.IsWindowVisible(hwnd)) return true;
                Native.GetClientRect(hwnd, out RECT r);
                long area = (long)(r.Right - r.Left) * (r.Bottom - r.Top);
                if (area > bestArea && r.Right - r.Left > 200 && r.Bottom - r.Top > 200) { best = hwnd; bestArea = area; }
                return true;
            }, IntPtr.Zero);
            return best;
        }

        /// <summary>The window's client area in physical screen pixels.</summary>
        public static RECT ClientOnScreen(IntPtr hwnd)
        {
            Native.SetThreadDpiAwarenessContext(Native.PerMonitorAwareV2);
            Native.GetClientRect(hwnd, out RECT r);
            var p = new POINT();
            Native.ClientToScreen(hwnd, ref p);
            return new RECT { Left = p.X, Top = p.Y, Right = p.X + r.Right, Bottom = p.Y + r.Bottom };
        }

        public static string Display(IntPtr hwnd)
        {
            Native.SetThreadDpiAwarenessContext(Native.PerMonitorAwareV2);
            var mon = Native.MonitorFromWindow(hwnd, 2);
            var info = new MONITORINFOEX { cbSize = Marshal.SizeOf<MONITORINFOEX>() };
            Native.GetMonitorInfo(mon, ref info);
            var dm = new DEVMODE { dmSize = (short)Marshal.SizeOf<DEVMODE>() };
            Native.EnumDisplaySettings(info.szDevice, -1, ref dm);
            return string.Format(CultureInfo.InvariantCulture,
                "{{\"device\":\"{0}\",\"width\":{1},\"height\":{2},\"hz\":{3},\"dpi\":{4}}}",
                info.szDevice.Replace("\\", "\\\\"), dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency,
                Native.GetDpiForWindow(hwnd));
        }

        static double Ms(long ticks) => Math.Round(ticks * TickMs, 2);

        /// <summary>
        /// Launches an app and watches its window until data is on screen. Times are milliseconds from the moment
        /// before the process starts: window visible, first frame with ink in the data region, and every change
        /// between white, black and themed frames (the launch flash). The data region is given in DIPs from the
        /// client area's top-left, so both apps are judged on the same spot of the same layout.
        /// </summary>
        public static string ColdStart(string exe, string args, int timeoutMs, int dataX, int dataY, int dataW,
            int dataH, double inkThreshold, string snapDir)
        {
            Native.SetThreadDpiAwarenessContext(Native.PerMonitorAwareV2);
            var events = new List<string>();
            var sw = Stopwatch.StartNew();
            var proc = Process.Start(new ProcessStartInfo(exe, args) { UseShellExecute = false });
            long tWindow = -1, tData = -1;
            IntPtr hwnd = IntPtr.Zero;
            Grabber frameGrab = null;
            RECT client = default;
            int dx = 0, dy = 0, dw = 0, dh = 0, patchSize = 0;
            string lastClass = null, display = "null";
            int samples = 0, snaps = 0;
            var gaps = new List<double>();
            long lastSample = 0;
            try
            {
                while (sw.ElapsedMilliseconds < timeoutMs)
                {
                    if (hwnd == IntPtr.Zero)
                    {
                        hwnd = FindWindowForPid(proc.Id);
                        if (hwnd == IntPtr.Zero) { Thread.Sleep(0); continue; }
                        tWindow = sw.ElapsedTicks;
                        Native.SetWindowPos(hwnd, Native.Topmost, 0, 0, 0, 0,
                            Native.SwpNoMove | Native.SwpNoSize | Native.SwpNoActivate);
                        double scale = Native.GetDpiForWindow(hwnd) / 96.0;
                        client = ClientOnScreen(hwnd);
                        display = Display(hwnd);
                        int cw = client.Right - client.Left, ch = client.Bottom - client.Top;
                        frameGrab = new Grabber(cw, ch);
                        dx = Math.Min(cw - 1, (int)(dataX * scale)); dy = Math.Min(ch - 1, (int)(dataY * scale));
                        dw = Math.Min(cw - dx, (int)(dataW * scale)); dh = Math.Min(ch - dy, (int)(dataH * scale));
                        patchSize = Math.Max(8, Math.Min(Math.Min(cw, ch) / 10, (int)(48 * scale)));
                    }

                    // One grab per sample: every GDI screen read costs a DWM readback, whatever its size.
                    frameGrab.Grab(client.Left, client.Top);
                    long now = sw.ElapsedTicks;
                    if (samples++ > 0) gaps.Add(Ms(now - lastSample));
                    lastSample = now;

                    // Launch flash: the worst of five patches across the window.
                    string frame = "themed"; int black = 0;
                    foreach (var (fx, fy) in new[] { (0.5, 0.5), (0.2, 0.3), (0.8, 0.3), (0.5, 0.85), (0.92, 0.92) })
                    {
                        int px = Math.Min(frameGrab.W - patchSize, (int)(frameGrab.W * fx));
                        int py = Math.Min(frameGrab.H - patchSize, (int)(frameGrab.H * fy));
                        string c = frameGrab.Classify(px, py, patchSize, patchSize);
                        if (c == "white") frame = "white";
                        if (c == "black") black++;
                    }
                    if (frame != "white" && black == 5) frame = "black";
                    if (frame != lastClass)
                    {
                        events.Add(string.Format(CultureInfo.InvariantCulture, "{{\"at_ms\":{0},\"frame\":\"{1}\"}}", Ms(now), frame));
                        lastClass = frame;
                        if (snapDir != null && frame != "themed")
                            frameGrab.SaveBmp(Path.Combine(snapDir, string.Format(CultureInfo.InvariantCulture, "flash-{0}-{1:0000}ms.bmp", frame, Ms(now))));
                    }

                    double ink = frameGrab.InkFraction(dx, dy, dw, dh);
                    if (snapDir != null && snaps < 60 && samples % 4 == 0)
                    {
                        frameGrab.SaveBmp(Path.Combine(snapDir, string.Format(CultureInfo.InvariantCulture, "data-{0:000}-{1:0000}ms-ink{2:0.000}.bmp", snaps++, Ms(now), ink)), dx, dy, dw, dh);
                    }
                    if (tData < 0 && ink >= inkThreshold)
                    {
                        tData = now;
                        if (snapDir != null) frameGrab.SaveBmp(Path.Combine(snapDir, "data-detected.bmp"), dx, dy, dw, dh);
                    }
                    if (tData >= 0 && Ms(now - tData) > 750) break;
                }
            }
            finally
            {
                frameGrab?.Dispose();
            }
            gaps.Sort();
            double gapMedian = gaps.Count > 0 ? gaps[gaps.Count / 2] : 0;
            return string.Format(CultureInfo.InvariantCulture,
                "{{\"pid\":{0},\"window_ms\":{1},\"data_ms\":{2},\"samples\":{3},\"sample_gap_ms\":{4},\"display\":{5},\"frames\":[{6}]}}",
                proc.Id, tWindow < 0 ? "null" : Ms(tWindow).ToString(CultureInfo.InvariantCulture),
                tData < 0 ? "null" : Ms(tData).ToString(CultureInfo.InvariantCulture), samples,
                gapMedian.ToString(CultureInfo.InvariantCulture), display, string.Join(",", events));
        }

        static INPUT Key(ushort vk, bool up) => new INPUT
        {
            type = 1,
            u = new InputUnion { ki = new KEYBDINPUT { wVk = vk, wScan = (ushort)Native.MapVirtualKey(vk, 0), dwFlags = up ? 2u : 0u } }
        };

        /// <summary>
        /// Keypress-to-glyph latency, Typometer-style. The target must be the foreground window with a terminal
        /// focused that echoes keys with the cursor hidden (echo.ps1), so only the typed glyph changes pixels. Stops
        /// at once if any other window comes to the foreground: keys only ever reach the window under test.
        /// </summary>
        public static string Latency(IntPtr hwnd, int count, int maxWaitMs, string snapDir)
        {
            Native.SetThreadDpiAwarenessContext(Native.PerMonitorAwareV2);
            var rng = new Random(11);
            var samples = new List<string>();
            int size = Marshal.SizeOf<INPUT>();
            var client = ClientOnScreen(hwnd);
            int cw = client.Right - client.Left, ch = client.Bottom - client.Top;
            string aborted = "null";

            // Calibrate: the first key's glyph shows where the echo line is.
            var full = new Grabber(cw, ch);
            var after = new Grabber(cw, ch);
            full.Grab(client.Left, client.Top);
            if (Native.GetForegroundWindow() != hwnd) return "{\"aborted\":\"target lost focus before calibration\"}";
            Native.SendInput(2, new[] { Key(0x58, false), Key(0x58, true) }, size);
            int minX = int.MaxValue, minY = int.MaxValue, maxX = -1, maxY = -1;
            var cal = Stopwatch.StartNew();
            while (cal.ElapsedMilliseconds < 2000 && maxX < 0)
            {
                Thread.Sleep(5);
                after.Grab(client.Left, client.Top);
                for (int y = 0; y < ch; y++)
                    for (int x = 0; x < cw; x++)
                    {
                        int i = (y * cw + x) * 4;
                        if (Math.Abs(full.Pixels[i] - after.Pixels[i]) + Math.Abs(full.Pixels[i + 1] - after.Pixels[i + 1]) + Math.Abs(full.Pixels[i + 2] - after.Pixels[i + 2]) > 60)
                        {
                            minX = Math.Min(minX, x); maxX = Math.Max(maxX, x); minY = Math.Min(minY, y); maxY = Math.Max(maxY, y);
                        }
                    }
            }
            if (snapDir != null) after.SaveBmp(Path.Combine(snapDir, "latency-calibration.bmp"));
            full.Dispose(); after.Dispose();
            if (maxX < 0) return "{\"aborted\":\"no glyph appeared during calibration\"}";
            int glyph = Math.Max(4, maxX - minX + 1), line = Math.Max(8, maxY - minY + 1);
            int sx = Math.Max(0, minX - glyph * 2), sy = Math.Max(0, minY - line / 2);
            int sw = Math.Min(cw - sx, glyph * 72), sh = Math.Min(ch - sy, line * 2);
            using var strip = new Grabber(sw, sh);
            Thread.Sleep(300);

            for (int n = 0; n < count; n++)
            {
                if (Native.GetForegroundWindow() != hwnd) { aborted = "\"target lost focus\""; break; }
                strip.Grab(client.Left + sx, client.Top + sy);
                ulong before = strip.Hash();
                ushort vk = (ushort)(0x41 + n % 26);
                long t0 = Stopwatch.GetTimestamp();
                Native.SendInput(1, new[] { Key(vk, false) }, size);
                double latency = -1;
                while (true)
                {
                    strip.Grab(client.Left + sx, client.Top + sy);
                    long t1 = Stopwatch.GetTimestamp();
                    if (strip.Hash() != before) { latency = (t1 - t0) * TickMs; break; }
                    if ((t1 - t0) * TickMs > maxWaitMs) break;
                }
                Native.SendInput(1, new[] { Key(vk, true) }, size);
                samples.Add(latency < 0 ? "null" : Math.Round(latency, 2).ToString(CultureInfo.InvariantCulture));
                Thread.Sleep(40 + rng.Next(80));
            }
            return string.Format(CultureInfo.InvariantCulture,
                "{{\"display\":{0},\"strip\":[{1},{2},{3},{4}],\"aborted\":{5},\"samples_ms\":[{6}]}}",
                Display(hwnd), sx, sy, sw, sh, aborted, string.Join(",", samples));
        }
    }
}
