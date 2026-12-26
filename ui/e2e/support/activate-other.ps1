# Activates the other of the two windows of the process `$ProcessId`, on the desktop this script runs on. For a desktop
# no screen shows: there is no foreground there, so the app cannot take the focus itself.
param([Parameter(Mandatory)][uint32]$ProcessId)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

public static class Windows
{
    [StructLayout(LayoutKind.Sequential)]
    struct ThreadInfo { public int size, flags; public IntPtr active, focus, capture, menu, move, caret; public int left, top, right, bottom; }
    delegate bool Visit(IntPtr window, IntPtr data);

    [DllImport("user32")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int size);
    [DllImport("user32", SetLastError = true)] static extern bool GetGUIThreadInfo(uint thread, ref ThreadInfo info);
    [DllImport("user32", SetLastError = true)] static extern bool AttachThreadInput(uint thread, uint to, bool attach);
    [DllImport("user32", SetLastError = true)] static extern IntPtr SetActiveWindow(IntPtr window);
    [DllImport("kernel32")] static extern uint GetCurrentThreadId();

    static IntPtr Active(uint thread)
    {
        var info = new ThreadInfo();
        info.size = Marshal.SizeOf(info);
        if (!GetGUIThreadInfo(thread, ref info)) throw new Win32Exception(Marshal.GetLastWin32Error());
        return info.active;
    }

    public static void ActivateOther(uint process)
    {
        var windows = new List<IntPtr>();
        uint thread = 0;
        EnumWindows((window, data) =>
        {
            uint owner, of = GetWindowThreadProcessId(window, out owner);
            var name = new StringBuilder(64);
            GetClassNameW(window, name, name.Capacity);
            if (owner == process && IsWindowVisible(window) && name.ToString() == "Tauri Window") { windows.Add(window); thread = of; }
            return true;
        }, IntPtr.Zero);
        if (windows.Count != 2) throw new InvalidOperationException("two windows expected, not " + windows.Count);
        IntPtr active = Active(thread);
        if (!windows.Contains(active)) throw new InvalidOperationException("none of the windows is active");
        IntPtr other = windows[0] == active ? windows[1] : windows[0];
        uint own = GetCurrentThreadId();
        if (!AttachThreadInput(own, thread, true)) throw new Win32Exception(Marshal.GetLastWin32Error());
        SetActiveWindow(other);
        AttachThreadInput(own, thread, false);
        if (Active(thread) != other) throw new InvalidOperationException("the other window did not get active");
    }
}
'@
[Windows]::ActivateOther($ProcessId)
