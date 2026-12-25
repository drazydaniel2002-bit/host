# Abre MajesticHost.exe con una carpeta de datos vacía, comprueba que pinta y que un clic hace algo, y guarda las fotos.
param([string]$Programa)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class V {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
}
'@
[void][V]::SetProcessDPIAware()
$env:MAJESTIC_HOST_DATOS = Join-Path $env:RUNNER_TEMP ('panel-' + [guid]::NewGuid())
$reloj = [Diagnostics.Stopwatch]::StartNew()
$p = Start-Process -FilePath $Programa -PassThru
while ($p.MainWindowHandle -eq 0) {
  if ($p.HasExited) { throw "se ha cerrado solo: $($p.ExitCode)" }
  if ($reloj.Elapsed.TotalSeconds -gt 40) { $p.Kill(); throw 'no abre su ventana en 40 s' }
  Start-Sleep -Milliseconds 50; $p.Refresh()
}
"ventana en $($reloj.ElapsedMilliseconds) ms"
$r = New-Object V+R
function Foto([string]$nombre) {
  [void][V]::GetWindowRect($p.MainWindowHandle, [ref]$script:r)
  $foto = New-Object Drawing.Bitmap ($script:r.r - $script:r.l), ($script:r.b - $script:r.t)
  $g = [Drawing.Graphics]::FromImage($foto)
  $g.CopyFromScreen($script:r.l, $script:r.t, 0, 0, $foto.Size)
  $foto.Save((Join-Path $PWD $nombre))
  $colores = @{}
  for ($x = 5; $x -lt $foto.Width; $x += 7) { for ($y = 5; $y -lt $foto.Height; $y += 7) { $colores[$foto.GetPixel($x, $y).ToArgb()] = 1 } }
  "$nombre $($foto.Width)x$($foto.Height), $($colores.Count) colores" | Out-Host
  $colores.Count
}
Start-Sleep 5
[void][V]::SetForegroundWindow($p.MainWindowHandle)
$antes = Foto 'ventana.png'
if ($antes -lt 40) { $p.Kill(); throw 'la ventana no pinta nada' }
# El + de «Tus servidores» abre el formulario de crear.
$escala = [V]::GetDpiForWindow($p.MainWindowHandle) / 96.0
[void][V]::SetCursorPos($r.l + [int](240 * $escala), $r.t + [int](101 * $escala)); Start-Sleep -Milliseconds 300
[V]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [V]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 2
[void](Foto 'ventana-crear.png')
$p.Refresh()
if ($p.HasExited) { throw "se ha cerrado al pulsar: $($p.ExitCode)" }
"memoria: $([int]($p.WorkingSet64 / 1MB)) MB, procesador: $([int]$p.TotalProcessorTime.TotalMilliseconds) ms"
if ((Get-FileHash ventana.png).Hash -eq (Get-FileHash ventana-crear.png).Hash) { $p.Kill(); throw 'no responde al clic' }
$p.Kill()
