param([int]$Repeat, [int]$Minutes)
$cdb = "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"
$release = (Resolve-Path ../../../target/release).Path
$env:_NT_SYMBOL_PATH = "$release;srv*C:\symbols*https://msdl.microsoft.com/download/symbols"
New-Item -ItemType Directory -Force stacks | Out-Null

function Record($label) {
  Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine | Format-List | Out-File "stacks/$label-processes.txt"
  foreach ($one in Get-Process | Where-Object { $_.Name -like "everytest*" -or $_.Name -like "*notes*" }) {
    & $cdb -pv -p $one.Id -lines -c "~*kn 60; q" *> "stacks/$label-$($one.Name)-$($one.Id).txt"
  }
  Get-ChildItem stacks -Filter "$label-*" | ForEach-Object { "$($_.Name) $($_.Length)" }
}

$end = (Get-Date).AddMinutes($Minutes)
$rounds = 0; $held = 0; $failed = 0; $slowest = 0
while ((Get-Date) -lt $end) {
  $rounds++
  $out = "$PWD\out.txt"
  $round = Start-Process "$release\everytest.exe" -ArgumentList "check","--reporter=line","--repeat-each=$Repeat","--workers=4","--grep","`"double clicks`"","notes.spec.ts" -PassThru -NoNewWindow -RedirectStandardOutput $out -RedirectStandardError "$PWD\err.txt"
  $null = $round.Handle
  if ($rounds -eq 1) { Start-Sleep 3; Record "control" }
  $said = $null
  while (-not $round.WaitForExit(20)) {
    if (-not $said -and (Select-String -Path $out -Pattern " passed \(" -Quiet)) { $said = Get-Date }
    if ($said -and ((Get-Date) - $said).TotalSeconds -gt 15) {
      $held++
      "round $rounds is held after its summary"
      Record "held$held"
      # what lets go of it
      foreach ($name in "everytest-desktop") {
        Get-CimInstance Win32_Process -Filter "Name='$name.exe'" | ForEach-Object { "$($_.ProcessId) child of $($_.ParentProcessId)" }
        Stop-Process -Name $name -Force -ErrorAction SilentlyContinue
      }
      "ended once the plugin was gone: $($round.WaitForExit(5000))"
      if (-not $round.HasExited) { $round.Kill() }
      break
    }
  }
  $round.WaitForExit()
  if ($said) { $slowest = [Math]::Max($slowest, ((Get-Date) - $said).TotalMilliseconds) }
  if (-not (Select-String -Path $out -Pattern "$Repeat passed" -Quiet)) { $failed++; Select-String -Path $out -Pattern "✗|plugin|closed|failed|Error" | Select-Object -First 25 | ForEach-Object { $_.Line }; Get-Content "$PWD\err.txt" -Tail 10
    foreach ($dump in Get-ChildItem C:\dumps -Filter *.dmp -ErrorAction SilentlyContinue) {
      & $cdb -z $dump.FullName -lines -c ".ecxr; kn 60; !analyze -v; ~*kn 40; q" *> "stacks/crash-$rounds-$($dump.Name).txt"
      "crash: stacks/crash-$rounds-$($dump.Name).txt"
      Remove-Item $dump.FullName
    } }
  if ($held -ge 3) { break }
}
"rounds $rounds, held $held, not passed $failed, slowest end after the summary $([int]$slowest) ms"
if ($rounds -lt 5 -or $failed -gt 0) { exit 1 }
