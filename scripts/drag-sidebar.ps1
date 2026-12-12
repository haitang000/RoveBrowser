param([int]$ProcessId, [int]$StartWidth)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class SidebarDrag {
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string name, string title);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr hwnd, int msg, int key, int point);
    public static void Run(IntPtr root, int width) {
        if (root == IntPtr.Zero) throw new Exception("Missing test window");
        SetThreadDpiAwarenessContext(new IntPtr(-4));
        double scale = GetDpiForWindow(root) / 96.0;
        Rect window, strip;
        GetWindowRect(root, out window);
        IntPtr child = IntPtr.Zero;
        while ((child = FindWindowEx(root, child, "STATIC", null)) != IntPtr.Zero) {
            if (!IsWindowVisible(child) || !GetWindowRect(child, out strip)
                || Math.Abs(strip.Right - window.Left - width * scale) > 2
                || Math.Abs(strip.Right - strip.Left - 6 * scale) > 1) continue;
            int start = (strip.Left + strip.Right) / 2;
            int y = (strip.Bottom - strip.Top) / 2;
            SendMessage(child, 0x201, 1, (y << 16) | (start - strip.Left));
            try {
                for (int dx = 4; dx <= 96; dx += 4) {
                    GetWindowRect(child, out strip);
                    int x = start + (int)Math.Round(dx * scale) - strip.Left;
                    SendMessage(child, 0x200, 1, (y << 16) | (x & 0xffff));
                    Thread.Sleep(16);
                }
                // Leave capture active while the test reads both real viewports.
                Console.ReadLine();
            } finally {
                SendMessage(child, 0x100, 27, 0); // Escape restores the original width.
            }
            return;
        }
        throw new Exception("Native sidebar handle not found");
    }
}
'@
[SidebarDrag]::Run((Get-Process -Id $ProcessId).MainWindowHandle, $StartWidth)
