# Abre el panel y le hace una foto cada tantos segundos, para ver si lo que enseña parpadea.
param([string]$Programa, [string]$Carpeta, [int]$Fotos, [int]$Cada)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$p = Start-Process -FilePath $Programa -PassThru
Start-Sleep 5
for ($i = 1; $i -le $Fotos; $i++) {
  $p.Refresh()
  if ($p.HasExited) { "$(Get-Date -Format HH:mm:ss) EL PANEL SE HA CERRADO: $($p.ExitCode)" | Out-File -Append (Join-Path $Carpeta 'panel.txt'); break }
  $todo = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $foto = New-Object Drawing.Bitmap $todo.Width, $todo.Height
  [Drawing.Graphics]::FromImage($foto).CopyFromScreen(0, 0, 0, 0, $foto.Size)
  $foto.Save((Join-Path $Carpeta ("foto-{0:d3}.png" -f $i)))
  $foto.Dispose()
  Start-Sleep $Cada
}
if (-not $p.HasExited) { $p.Kill() }
