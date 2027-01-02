param($what, $file)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
if ($what -eq 'run') {
  $studio = Get-Process everytest-studio | Where-Object MainWindowHandle | Select-Object -First 1
  (New-Object -ComObject WScript.Shell).AppActivate($studio.Id); Start-Sleep 1
  [Windows.Forms.SendKeys]::SendWait('^r'); exit
}
Get-Process everytest-studio -ErrorAction SilentlyContinue | ForEach-Object { "window: $($_.MainWindowTitle) $($_.MainWindowHandle)" }
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$picture = New-Object Drawing.Bitmap $screen.Width, $screen.Height
[Drawing.Graphics]::FromImage($picture).CopyFromScreen($screen.Location, [Drawing.Point]::Empty, $screen.Size)
$picture.Save($file)
