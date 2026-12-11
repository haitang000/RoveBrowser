param(
  [Parameter(Mandatory = $true)][int]$ProcessId,
  [Parameter(Mandatory = $true)][ValidateSet('click-page', 'ctrl-j', 'ctrl-r', 'f5', 'ctrl-shift-f', 'ctrl-shift-y', 'ctrl-alt-r', 'ctrl-0', 'escape', 'ctrl-wheel-up', 'ctrl-wheel-down', 'wheel-down', 'drag-tab', 'cancel-tab-drag')][string]$Action,
  [double]$xFrac = 0.62,
  [double]$yFrac = 0.5,
  [double]$FromXFrac,
  [double]$FromYFrac
)
# Sends trusted OS input to a Rove test window. CDP-injected keys bypass
# WebView2's AcceleratorKeyPressed, so native smoke tests that exercise page
# accelerators use real keybd_event input through this helper.
Add-Type -Name Win -Namespace Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpiContext);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
[DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT point);
[DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, uint dwData, UIntPtr dwExtraInfo);
[DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
public struct POINT { public int X; public int Y; }
'@
# Both GetWindowRect and SetCursorPos must use physical screen pixels, even
# when the test window is on a scaled display and PowerShell is DPI unaware.
[Native.Win]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$handle = (Get-Process -Id $ProcessId).MainWindowHandle
if ($handle -eq [IntPtr]::Zero) { Write-Output 'no-window'; exit 1 }
[Native.Win]::ShowWindow($handle, 9) | Out-Null
[Native.Win]::SetWindowPos($handle, [IntPtr](-1), 0, 0, 0, 0, 0x0013) | Out-Null
[Native.Win]::SetForegroundWindow($handle) | Out-Null
Start-Sleep -Milliseconds 400
$rect = New-Object Native.Win+RECT
[Native.Win]::GetWindowRect($handle, [ref]$rect) | Out-Null
$cursor = New-Object Native.Win+POINT
[Native.Win]::GetCursorPos([ref]$cursor) | Out-Null
$oldX = $cursor.X; $oldY = $cursor.Y
$x = [int]($rect.Left + ($rect.Right - $rect.Left) * $xFrac)
$y = [int]($rect.Top + ($rect.Bottom - $rect.Top) * $yFrac)
if ($Action -in 'drag-tab', 'cancel-tab-drag') {
  if ([Native.Win]::GetForegroundWindow() -ne $handle) {
    [Native.Win]::SetWindowPos($handle, [IntPtr](-2), 0, 0, 0, 0, 0x0013) | Out-Null
    throw 'The Rove test window did not receive foreground focus.'
  }
  $fromX = [int]($rect.Left + ($rect.Right - $rect.Left) * $FromXFrac)
  $fromY = [int]($rect.Top + ($rect.Bottom - $rect.Top) * $FromYFrac)
  [Native.Win]::SetCursorPos($fromX, $fromY) | Out-Null
  [Native.Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  try {
    Start-Sleep -Milliseconds 80
    [Native.Win]::SetCursorPos(($fromX + 12), $fromY) | Out-Null
    Start-Sleep -Milliseconds 160
    for ($step = 1; $step -le 12; $step++) {
      [Native.Win]::SetCursorPos([int]($fromX + ($x - $fromX) * $step / 12), [int]($fromY + ($y - $fromY) * $step / 12)) | Out-Null
      Start-Sleep -Milliseconds 16
    }
    Start-Sleep -Milliseconds 250
    if ($Action -eq 'cancel-tab-drag') {
      [Native.Win]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero)
      [Native.Win]::keybd_event(0x1B, 0, 2, [UIntPtr]::Zero)
      Start-Sleep -Milliseconds 60
    }
  } finally {
    [Native.Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    [Native.Win]::SetCursorPos($oldX, $oldY) | Out-Null
    [Native.Win]::SetWindowPos($handle, [IntPtr](-2), 0, 0, 0, 0, 0x0013) | Out-Null
  }
  Write-Output "action=$Action targetPid=$ProcessId from=$fromX,$fromY to=$x,$y"
  exit
}
# Click into the page so the page WebView owns keyboard focus.
[Native.Win]::SetCursorPos($x, $y) | Out-Null
[Native.Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
[Native.Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 350
if ([Native.Win]::GetForegroundWindow() -ne $handle) {
  [Native.Win]::SetCursorPos($oldX, $oldY) | Out-Null
  [Native.Win]::SetWindowPos($handle, [IntPtr](-2), 0, 0, 0, 0, 0x0013) | Out-Null
  throw 'The Rove test window did not receive foreground focus; no keyboard input was sent.'
}
function Send-Key([byte]$key, [bool]$ctrl, [bool]$shift = $false, [bool]$alt = $false) {
  if ($ctrl) {
    [Native.Win]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 30
  }
  if ($shift) { [Native.Win]::keybd_event(0x10, 0, 0, [UIntPtr]::Zero) }
  if ($alt) { [Native.Win]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero) }
  [Native.Win]::keybd_event($key, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 60
  [Native.Win]::keybd_event($key, 0, 2, [UIntPtr]::Zero)
  if ($alt) { [Native.Win]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero) }
  if ($shift) { [Native.Win]::keybd_event(0x10, 0, 2, [UIntPtr]::Zero) }
  if ($ctrl) { [Native.Win]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero) }
  Start-Sleep -Milliseconds 300
}
switch ($Action) {
  'click-page' { }
  'ctrl-j' { Send-Key 0x4A $true }   # Ctrl+J
  'ctrl-r' { Send-Key 0x52 $true }
  'f5' { Send-Key 0x74 $false }
  'ctrl-shift-f' { Send-Key 0x46 $true $true }
  'ctrl-shift-y' { Send-Key 0x59 $true $true }
  'ctrl-alt-r' { Send-Key 0x52 $true $false $true }
  'ctrl-0' { Send-Key 0x30 $true }
  'escape' { Send-Key 0x1B $false }  # Esc
  { $_ -in 'ctrl-wheel-up', 'ctrl-wheel-down', 'wheel-down' } {
    $ctrl = $_ -ne 'wheel-down'
    $delta = if ($_ -eq 'ctrl-wheel-up') { [uint32]120 } else { [BitConverter]::ToUInt32([BitConverter]::GetBytes(-120), 0) }
    if ($ctrl) { [Native.Win]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero) }
    try {
      [Native.Win]::mouse_event(0x0800, 0, 0, $delta, [UIntPtr]::Zero)
      Start-Sleep -Milliseconds 100
    } finally {
      if ($ctrl) { [Native.Win]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero) }
    }
  }
}
[Native.Win]::SetCursorPos($oldX, $oldY) | Out-Null
[Native.Win]::SetWindowPos($handle, [IntPtr](-2), 0, 0, 0, 0, 0x0013) | Out-Null
Write-Output "action=$Action targetPid=$ProcessId click=$x,$y"
