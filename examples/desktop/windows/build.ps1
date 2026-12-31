# Builds the sample apps with the compiler that is part of Windows.
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$out = Join-Path $here 'build'
New-Item -ItemType Directory -Force $out | Out-Null
$net = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$forms = '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll'
$wpf = 'PresentationFramework', 'PresentationCore', 'WindowsBase' | ForEach-Object { "/reference:$net\WPF\$_.dll" }
$wpf += $forms
$wpf += "/reference:$net\System.Xaml.dll"
foreach ($app in @{ Notes = $forms; Workbench = $forms; Order = $wpf }.GetEnumerator()) {
  & "$net\csc.exe" /nologo /codepage:65001 /target:winexe /optimize+ $app.Value "/out:$out\$($app.Key).exe" "$here\$($app.Key).cs" "$here\Effects.cs"
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
& "$net\csc.exe" /nologo /codepage:65001 /target:winexe /optimize+ /define:NOISY $wpf "/out:$out\Noisy.exe" "$here\Order.cs" "$here\Effects.cs"
exit $LASTEXITCODE
