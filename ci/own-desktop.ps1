# Runs a command on a Windows desktop of its own, which no screen shows: the windows of the UI tests neither cover what the user
# works on nor take the focus from it, and no key the user presses reaches them. The app, the WebDriver and the web view
# inherit the desktop from the command. Whatever ends this script ends every program it started.
#
# Usage (PowerShell): ./ci/own-desktop.ps1 <command> [arguments…]
# With NOESIS_UI_SHOW=1 the command runs on the desktop of the user, to watch it.
#
# On such a desktop no window is in the foreground, and the app cannot take the focus itself: NOESIS_OWN_DESKTOP=1 tells
# the tests, which then switch between windows another way (`ui/e2e/support/activate-other.ps1`).

$ErrorActionPreference = 'Stop'
# Not the file without an extension npm puts beside `pnpm.cmd`: a shell script, which Windows cannot start.
$command = Get-Command $args[0] -CommandType Application -All | Where-Object Extension -In '.exe', '.cmd', '.bat' | Select-Object -First 1
if (-not $command) { throw "no program $($args[0])" }
$rest = @($args | Select-Object -Skip 1 | ForEach-Object { "$_" })
if ($env:NOESIS_UI_SHOW -eq '1') {
    $env:NOESIS_OWN_DESKTOP = $null
    & $command @rest
    exit $LASTEXITCODE
}

Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

public static class OwnDesktop
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct StartupInfo
    {
        public int cb; public string reserved, desktop, title;
        public int x, y, width, height, columns, rows, fill, flags;
        public short show, reserved2Size; public IntPtr reserved2, input, output, error;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInfo { public IntPtr process, thread; public int processId, threadId; }
    [StructLayout(LayoutKind.Sequential)]
    struct JobLimits
    {
        public long processTime, jobTime; public uint flags; public UIntPtr minSet, maxSet; public uint activeProcesses;
        public UIntPtr affinity; public uint priority, scheduling;
        public ulong reads, writes, others, readBytes, writtenBytes, otherBytes;
        public UIntPtr processMemory, jobMemory, peakProcess, peakJob;
    }
    const uint GenericAll = 0x10000000, KillOnClose = 0x2000, Suspended = 4, UnicodeEnvironment = 0x400, Infinite = 0xFFFFFFFF;
    const int ExtendedLimits = 9;

    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, uint flags, uint access, IntPtr security);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateJobObjectW(IntPtr security, string name);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool SetInformationJobObject(IntPtr job, int kind, ref JobLimits limits, int size);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool TerminateJobObject(IntPtr job, uint code);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessW(string file, System.Text.StringBuilder line, IntPtr processSecurity, IntPtr threadSecurity,
        bool inherit, uint flags, IntPtr environment, string directory, ref StartupInfo startup, out ProcessInfo info);
    [DllImport("kernel32", SetLastError = true)] static extern uint ResumeThread(IntPtr thread);
    [DllImport("kernel32", SetLastError = true)] static extern bool TerminateProcess(IntPtr process, uint code);
    [DllImport("kernel32", SetLastError = true)] static extern uint WaitForMultipleObjects(int count, IntPtr[] handles, bool all, uint ms);
    [DllImport("kernel32", SetLastError = true)] static extern bool GetExitCodeProcess(IntPtr process, out int code);

    static T Checked<T>(T result) where T : IEquatable<T>
    {
        if (result.Equals(default(T))) throw new Win32Exception(Marshal.GetLastWin32Error());
        return result;
    }

    /// Runs `line` in `directory` until it or `parent` ends, and gives its exit code.
    public static int Run(string line, string directory, Process parent)
    {
        string name = "noesis-ui-" + Process.GetCurrentProcess().Id;
        // Both handles stay open until this process ends, however it ends: the system then ends the job and its desktop.
        Checked(CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, GenericAll, IntPtr.Zero).ToInt64());
        IntPtr job = CreateJobObjectW(IntPtr.Zero, null);
        Checked(job.ToInt64());
        var limits = new JobLimits { flags = KillOnClose };
        Checked(SetInformationJobObject(job, ExtendedLimits, ref limits, Marshal.SizeOf(limits)));

        var startup = new StartupInfo { desktop = "winsta0\\" + name };
        startup.cb = Marshal.SizeOf(startup);
        ProcessInfo info;
        Checked(CreateProcessW(null, new System.Text.StringBuilder(line), IntPtr.Zero, IntPtr.Zero, true, Suspended | UnicodeEnvironment,
            IntPtr.Zero, directory, ref startup, out info));
        if (!AssignProcessToJobObject(job, info.process))
        {
            var error = new Win32Exception(Marshal.GetLastWin32Error());
            TerminateProcess(info.process, 1);
            throw error;
        }
        ResumeThread(info.thread);
        uint ended = WaitForMultipleObjects(2, new[] { info.process, parent.Handle }, false, Infinite);
        int code = 1;
        if (ended == 0) GetExitCodeProcess(info.process, out code);
        TerminateJobObject(job, 1);
        return code;
    }
}
'@

$env:NOESIS_OWN_DESKTOP = '1'
# As the C runtime splits a command line: quotes around an argument, backslashes doubled before a quote.
$quoted = @($command.Source) + $rest | ForEach-Object { '"' + ($_ -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' }
$line = $quoted -join ' '
if ($command.Source -match '\.(cmd|bat)$') { $line = "`"$env:ComSpec`" /d /s /c `"$line`"" }
$parent = (Get-Process -Id $PID).Parent
exit [OwnDesktop]::Run($line, (Get-Location).ProviderPath, $parent)
