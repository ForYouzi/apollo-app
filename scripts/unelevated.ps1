# Runs a command line as this user without administrator rights, as programs run for most
# people: CI's Windows user has them, and apollo-core brings nothing back for an administrator.
param([Parameter(Mandatory)][string]$Line, [int]$Seconds = 60)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class Unelevated {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Startup { public int cb; public string a, b, c; public int x, y, w, h, cx, cy, fill, flags; public short show, n; public IntPtr r, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct Started { public IntPtr process, thread; public int pid, tid; }
  [StructLayout(LayoutKind.Sequential)] struct Label { public IntPtr sid; public int attributes; }
  [DllImport("advapi32.dll", SetLastError = true)] static extern bool OpenProcessToken(IntPtr p, uint access, out IntPtr token);
  [DllImport("advapi32.dll", SetLastError = true)] static extern bool CreateRestrictedToken(IntPtr token, uint flags, int a, IntPtr b, int c, IntPtr d, int e, IntPtr f, out IntPtr made);
  [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool ConvertStringSidToSidW(string text, out IntPtr sid);
  [DllImport("advapi32.dll")] static extern int GetLengthSid(IntPtr sid);
  [DllImport("advapi32.dll", SetLastError = true)] static extern bool SetTokenInformation(IntPtr token, int kind, ref Label value, int size);
  [DllImport("advapi32.dll", SetLastError = true)] static extern bool GetTokenInformation(IntPtr token, int kind, out int value, int size, out int needed);
  [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool CreateProcessAsUserW(IntPtr token, string app, StringBuilder line, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr env, string dir, ref Startup s, out Started p);
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
  [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
  [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr h, out int code);
  static void Check(bool ok) { if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error()); }
  [StructLayout(LayoutKind.Sequential)] struct Acl { public IntPtr list; }
  [DllImport("advapi32.dll", SetLastError = true)] static extern bool SetTokenInformation(IntPtr token, int kind, ref Acl value, int size);
  [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool ConvertStringSecurityDescriptorToSecurityDescriptorW(string text, int revision, out IntPtr made, IntPtr size);
  [DllImport("advapi32.dll", SetLastError = true)] static extern bool GetSecurityDescriptorDacl(IntPtr made, out bool there, out IntPtr list, out bool defaulted);
  public static int Run(string line, int seconds) {
    IntPtr own, token, medium; int elevated, needed, code;
    Check(OpenProcessToken(GetCurrentProcess(), 0xF01FF, out own));
    const uint LUA_TOKEN = 4;
    Check(CreateRestrictedToken(own, LUA_TOKEN, 0, IntPtr.Zero, 0, IntPtr.Zero, 0, IntPtr.Zero, out token));
    Check(ConvertStringSidToSidW("S-1-16-8192", out medium));
    var label = new Label { sid = medium, attributes = 0x20 };
    Check(SetTokenInformation(token, 25, ref label, Marshal.SizeOf(label) + GetLengthSid(medium)));
    Check(GetTokenInformation(token, 20, out elevated, 4, out needed));
    if (elevated != 0) throw new Exception("still an administrator");
    // What an administrator makes is the administrators': as this user alone, its programs could not
    // end one another.
    IntPtr made; Acl mine; bool there, defaulted;
    var user = System.Security.Principal.WindowsIdentity.GetCurrent().User.Value;
    Check(ConvertStringSecurityDescriptorToSecurityDescriptorW("D:(A;;GA;;;SY)(A;;GA;;;" + user + ")", 1, out made, IntPtr.Zero));
    Check(GetSecurityDescriptorDacl(made, out there, out mine.list, out defaulted));
    Check(SetTokenInformation(token, 6, ref mine, IntPtr.Size));
    var startup = new Startup(); startup.cb = Marshal.SizeOf(startup);
    Started p;
    Check(CreateProcessAsUserW(token, null, new StringBuilder(line), IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, null, ref startup, out p));
    if (WaitForSingleObject(p.process, (uint)seconds * 1000) != 0) throw new Exception("still running after " + seconds + " s");
    Check(GetExitCodeProcess(p.process, out code));
    return code;
  }
}
'@
exit [Unelevated]::Run($Line, $Seconds)
