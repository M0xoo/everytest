param([int]$Minutes, [int]$Job)
$plugin = (Resolve-Path ../../../target/release/everytest-desktop.exe).Path
$env:APP = (Resolve-Path build/Notes.exe).Path
$ways = @("other steady", "same steady", "alone steady", "leak steady", "other restart", "same restart", "alone restart", "early restart", "leak restart")
$sum = @{}
$end = (Get-Date).AddMinutes($Minutes); $n = $Job * 2
while ((Get-Date) -lt $end) {
  $way = $ways[$n % $ways.Count]; $n++
  $env:HAMMER, $env:STATE = $way.Split(" ")
  $lines = & $plugin 2>&1 | ForEach-Object { "$_" }
  $code = $LASTEXITCODE
  $last = ($lines | Select-String "looks," | Select-Object -Last 1)
  $done = [bool]($lines | Select-String "HAMMER DONE")
  "$way -> code $code, done $done, $last $(($lines | Select-String 'panicked' | Select-Object -Last 1))"
  if (-not $sum[$way]) { $sum[$way] = @(0, 0) }
  $sum[$way][0]++; if (-not $done) { $sum[$way][1]++ }
}
foreach ($way in $ways) { "SUM ${way}: $($sum[$way][1]) of $($sum[$way][0]) crashed" }
if (-not ($sum.Values | Where-Object { $_[0] -gt 0 })) { exit 1 }
