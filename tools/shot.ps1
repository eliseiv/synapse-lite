param([int]$ProcId, [string]$Out)
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public class W3 { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r); [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint f);
public struct RECT { public int L,T,R,B; } }
'@
[W3]::SetProcessDPIAware() | Out-Null
$h = (Get-Process -Id $ProcId).MainWindowHandle
$r = New-Object W3+RECT
[W3]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.R - $r.L; $hh = $r.B - $r.T
$bmp = New-Object Drawing.Bitmap $w, $hh
$g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
[W3]::PrintWindow($h, $dc, 2) | Out-Null; $g.ReleaseHdc($dc)
$s = New-Object Drawing.Bitmap ([int]($w / 2)), ([int]($hh / 2))
$g2 = [Drawing.Graphics]::FromImage($s); $g2.InterpolationMode = 'HighQualityBicubic'
$g2.DrawImage($bmp, 0, 0, $s.Width, $s.Height); $s.Save($Out)
