# The icon by the clock, for the sharing test: click it, or pick a line of its menu, the way Windows
# reports a click on it, without moving the mouse. Prints the menu's lines, or "gone" with no icon.
param([Parameter(Mandatory)][string]$Exe, [string]$Pick = "")
$ErrorActionPreference = "Stop"
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Tray {
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetMenuString(IntPtr m, uint i, StringBuilder s, int n, uint f);
  [StructLayout(LayoutKind.Sequential)] struct Id { public int size; public IntPtr h; public uint id; public Guid guid; }
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int l, t, r, b; }
  [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref Id i, out Rect r);
  public static IntPtr Find(uint pid, string cls, bool seen) {
    IntPtr got = IntPtr.Zero;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      var s = new StringBuilder(64); GetClassName(h, s, 64);
      if (p == pid && s.ToString() == cls && (!seen || IsWindowVisible(h))) { got = h; return false; }
      return true;
    }, IntPtr.Zero);
    return got;
  }
  public static bool Shown(IntPtr h) {
    for (uint n = 0; n < 16; n++) { var i = new Id { h = h, id = n }; i.size = Marshal.SizeOf(i); Rect r; if (Shell_NotifyIconGetRect(ref i, out r) == 0) return true; }
    return false;
  }
}
"@
$app = Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $Exe } | Select-Object -First 1
$icon = if ($app) { [Tray]::Find($app.ProcessId, "tray_icon_app", $false) } else { [IntPtr]::Zero }
if ($icon -eq [IntPtr]::Zero -or -not [Tray]::Shown($icon)) { "gone"; exit }
if (-not $Pick) { "shown"; exit }
$TRAY = 6002; $LEFT_UP = 0x202; $RIGHT_UP = 0x205; $KEY = 0x100
if ($Pick -eq "click") { [void][Tray]::PostMessage($icon, $TRAY, 0, $LEFT_UP); "clicked"; exit }
[void][Tray]::PostMessage($icon, $TRAY, 0, $RIGHT_UP)
$box = [IntPtr]::Zero
for ($i = 0; $i -lt 40 -and $box -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 50; $box = [Tray]::Find($app.ProcessId, "#32768", $true) }
if ($box -eq [IntPtr]::Zero) { "no menu"; exit }
$menu = [Tray]::SendMessage($box, 0x1E1, 0, 0)  # MN_GETHMENU
$lines = @(for ($i = 0; $i -lt [Tray]::GetMenuItemCount($menu); $i++) {
  $s = [Text.StringBuilder]::new(64); [void][Tray]::GetMenuString($menu, $i, $s, 64, 0x400); $s.ToString()
}) | Where-Object { $_ }
$at = [Array]::IndexOf(@($lines), $Pick)
if ($at -lt 0) { [void][Tray]::PostMessage($icon, $KEY, 0x1B, 0) }
else {
  for ($i = 0; $i -le $at; $i++) { [void][Tray]::PostMessage($icon, $KEY, 0x28, 0); Start-Sleep -Milliseconds 60 }
  [void][Tray]::PostMessage($icon, $KEY, 0x0D, 0)
}
$lines -join "|"
