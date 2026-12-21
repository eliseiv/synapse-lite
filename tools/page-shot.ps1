# Screenshot one page of the settings window without touching the real app:
#   powershell -File tools\page-shot.ps1 -Page pad -Tab 0 -Out C:\...\pad0.png [-Instance a] [-Scroll 0]
# Window-only run (no tray), own instance, own config folder. -Scroll N scrolls the page down N times.
param([string]$Page = 'home', [int]$Tab = 0, [string]$Out, [string]$Instance = 'shot', [int]$Scroll = 0,
      [string]$Exe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'target\release\synapse-lite.exe'))
$env:SYNAPSE_LITE_NO_TRAY = '1'
$env:SYNAPSE_LITE_INSTANCE = $Instance
if (-not $env:SYNAPSE_LITE_DIR) { $env:SYNAPSE_LITE_DIR = Join-Path $env:TEMP "synapse-lite-shot-$Instance" }
New-Item -ItemType Directory -Force $env:SYNAPSE_LITE_DIR | Out-Null
$p = Start-Process $Exe -ArgumentList @('--ui', $Page, "$Tab") -PassThru
Start-Sleep -Seconds 5
if ($Scroll -gt 0) {
  Add-Type @'
using System; using System.Runtime.InteropServices;
public class PS1 { [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r); public struct R { public int L,T,Ri,B; } }
'@
  $h = (Get-Process -Id $p.Id).MainWindowHandle; $r = New-Object PS1+R; [PS1]::GetWindowRect($h, [ref]$r) | Out-Null
  $x = [int](($r.L + $r.Ri) / 2); $y = [int](($r.T + $r.B) / 2)
  for ($i = 0; $i -lt $Scroll; $i++) { [PS1]::PostMessage($h, 0x20A, [IntPtr]((-120) -shl 16), [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF))) | Out-Null; Start-Sleep -Milliseconds 150 }
  Start-Sleep -Milliseconds 800
}
& (Join-Path $PSScriptRoot 'shot.ps1') -ProcId $p.Id -Out $Out
Stop-Process -Id $p.Id -Force
