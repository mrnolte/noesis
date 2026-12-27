# Answers the open dialog of the system that the process `$ProcessId` shows, on the desktop this script runs on, with
# messages to its controls: no key and no pointer, so it works on a desktop no screen shows and takes nothing from the
# user. `$Path` is typed as the name; without one the dialog is cancelled. A folder is chosen by going into it and
# pressing `$Button`, the button for folders.
param([Parameter(Mandatory)][uint32]$ProcessId, [string]$Path = '', [string]$Button = '')
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class OpenDialog
{
    delegate bool Visit(IntPtr window, IntPtr data);
    [DllImport("user32")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [DllImport("user32")] static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr data);
    [DllImport("user32")] static extern bool IsWindow(IntPtr window);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32")] static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32")] static extern IntPtr GetWindow(IntPtr window, uint which);
    [DllImport("user32")] static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int size);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr size, StringBuilder text);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr size, string text);
    [DllImport("user32")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
    const uint SetText = 0x000C, GetText = 0x000D, Click = 0x00F5, Owner = 4;
    /// The ids of the buttons „Open“ and „Cancel“ of every dialog.
    const int Open = 1, Cancel = 2;

    static string ClassOf(IntPtr window) { var name = new StringBuilder(64); GetClassNameW(window, name, name.Capacity); return name.ToString(); }
    static string TextOf(IntPtr window) { var text = new StringBuilder(1024); SendMessageW(window, GetText, (IntPtr)text.Capacity, text); return text.ToString(); }

    static IntPtr Until(Func<IntPtr> look, string what)
    {
        for (var end = DateTime.UtcNow.AddSeconds(30); DateTime.UtcNow < end; Thread.Sleep(50))
        {
            IntPtr found = look();
            if (found != IntPtr.Zero) return found;
        }
        throw new TimeoutException(what);
    }

    static IntPtr Child(IntPtr parent, Func<IntPtr, bool> wanted)
    {
        IntPtr found = IntPtr.Zero;
        EnumChildWindows(parent, (window, data) => { if (IsWindowVisible(window) && wanted(window)) { found = window; return false; } return true; }, IntPtr.Zero);
        return found;
    }

    static IntPtr Dialog(uint process)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, data) =>
        {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner == process && IsWindowVisible(window) && ClassOf(window) == "#32770") { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    static void Press(IntPtr dialog, Func<IntPtr, bool> button, string what)
    {
        PostMessageW(Until(() => Child(dialog, window => ClassOf(window) == "Button" && button(window)), "no button " + what), Click, IntPtr.Zero, IntPtr.Zero);
    }

    static void Name(IntPtr dialog, string path)
    {
        IntPtr field = Until(() => Child(dialog, window => ClassOf(window) == "Edit" && ClassOf(GetParent(window)) == "ComboBox"), "no field for the name");
        // The dialog fills its field while it opens: written until it holds.
        Until(() => { SendMessageW(field, SetText, IntPtr.Zero, path); return TextOf(field) == path ? field : IntPtr.Zero; }, "the field takes no name");
    }
    [DllImport("user32")] static extern IntPtr GetParent(IntPtr window);

    public static string Answer(uint process, string path, string folderButton)
    {
        IntPtr dialog = Until(() => Dialog(process), "no open dialog");
        IntPtr owner = GetWindow(dialog, Owner);
        // In front of its window and modal to it.
        if (owner == IntPtr.Zero || ClassOf(owner) != "Tauri Window") throw new InvalidOperationException("the dialog belongs to no window of the app");
        Until(() => !IsWindowEnabled(owner) ? owner : IntPtr.Zero, "the window behind the dialog takes input");
        string title = TextOf(dialog);
        if (path == "") Press(dialog, window => GetDlgCtrlID(window) == Cancel, "Cancel");
        else
        {
            Name(dialog, path);
            Press(dialog, window => GetDlgCtrlID(window) == Open, "Open");
            if (folderButton != "")
            {
                // In the folder once its name left the field.
                IntPtr field = Child(dialog, window => ClassOf(window) == "Edit" && ClassOf(GetParent(window)) == "ComboBox");
                Until(() => TextOf(field) != path ? field : IntPtr.Zero, "the dialog does not go into the folder");
                Press(dialog, window => TextOf(window).Replace("&", "") == folderButton, folderButton);
            }
        }
        Until(() => IsWindow(dialog) ? IntPtr.Zero : (IntPtr)1, "the dialog stays open");
        return title;
    }
}
'@
[OpenDialog]::Answer($ProcessId, $Path, $Button)
