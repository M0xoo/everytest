# Runs on a GitHub runner only: this Windows checks a project on itself over its own SSH server.
#   windows.ps1 <folder with the programs of EveryTest>
param([string] $programs)
$ErrorActionPreference = 'Stop'
Start-Service sshd
New-Item -ItemType Directory -Force "$HOME\.ssh" | Out-Null
ssh-keygen -q -t ed25519 -N '' -f "$HOME\.ssh\id_ed25519"
$keys = "$env:ProgramData\ssh\administrators_authorized_keys"
Copy-Item "$HOME\.ssh\id_ed25519.pub" $keys
icacls $keys /inheritance:r /grant 'Administrators:F' /grant 'SYSTEM:F' | Out-Null
"Host pc`n HostName 127.0.0.1`n StrictHostKeyChecking accept-new" | Out-File -Encoding ascii "$HOME\.ssh\config"
$project = "$env:RUNNER_TEMP\my shop"
New-Item -ItemType Directory -Force "$project\tests" | Out-Null
"import { test, expect } from 'everytest';`ntest('adds', () => { expect(1 + 1).toBe(2); });" | Out-File -Encoding ascii "$project\tests\a.spec.ts"
"office:`n  machines: { windows: { ssh: pc } }" | Out-File -Encoding ascii "$project\machines.yml"
git -C $project init -q

function Check([string] $name, [string] $on) {
  $start = [Diagnostics.ProcessStartInfo]::new("$programs\everytest.exe", "check --on $on")
  $start.WorkingDirectory = $project; $start.RedirectStandardOutput = $true; $start.RedirectStandardError = $true
  $watch = [Diagnostics.Stopwatch]::StartNew()
  $check = [Diagnostics.Process]::Start($start)
  $output = $check.StandardOutput.ReadToEndAsync(); $errors = $check.StandardError.ReadToEndAsync()
  $isOver = $check.WaitForExit(90000) -and $output.Wait(5000) -and $errors.Wait(5000)
  $left = @(Get-Process ssh, everytest-ssh -ErrorAction SilentlyContinue)
  if (-not $isOver) { $check.Kill(); $left | Stop-Process -Force; [void] $output.Wait(5000); [void] $errors.Wait(5000) }
  "=== $name, $([int] $watch.Elapsed.TotalSeconds) s"; $output.Result; $errors.Result
  if (-not $isOver) { throw "$name`: the command does not come back" }
  if ($check.ExitCode -or $output.Result -notmatch '1 passed') { throw "$name`: the test did not pass" }
  if ($left) { throw "$name`: $($left.Name) lives on" }
}

Check 'a new machine' office
1..5 | ForEach-Object { Check "again, $_" office }

# The connection ends twice while a test prints, and the output has every line once all the same.
"import { test } from 'everytest';`ntest('counts', async () => { for (let line = 1; line <= 100; line++) { console.log('line ' + line); await new Promise(resolve => setTimeout(resolve, 100)); } });" |
  Out-File -Encoding ascii "$project\tests\a.spec.ts"
$said = "$env:RUNNER_TEMP\said.txt"; $told = "$env:RUNNER_TEMP\told.txt"
$check = Start-Process "$programs\everytest.exe" 'check --on office' -WorkingDirectory $project -NoNewWindow -PassThru -RedirectStandardOutput $said -RedirectStandardError $told
$null = $check.Handle # without it there is no exit code later
foreach ($line in 10, 40) {
  $end = (Get-Date).AddSeconds(60)
  while (-not (Select-String -Quiet "^\s*line $line\s*$" $said)) {
    if ((Get-Date) -gt $end) { Get-Content $said, $told; throw "line $line never came" }
    Start-Sleep -Milliseconds 100
  }
  Stop-Process -Name ssh -Force
}
$isOver = $check.WaitForExit(90000)
'=== a lost connection'; Get-Content $said, $told
if (-not $isOver) { $check.Kill(); throw 'a lost connection: the command does not come back' }
$lines = @(Select-String '^\s*line (\d+)\s*$' $said | ForEach-Object { $_.Matches[0].Groups[1].Value }) -join ' '
if ($check.ExitCode -or $lines -ne ((1..100) -join ' ')) { throw "a lost connection: it has the lines $lines" }
$lost = @(Select-String 'The run should go on there' $said, $told).Count
if ($lost -ne 2) { throw "the connection was lost $lost times and not twice" }
"import { test, expect } from 'everytest';`ntest('adds', () => { expect(1 + 1).toBe(2); });" | Out-File -Encoding ascii "$project\tests\a.spec.ts"

# The session over there still runs from the folder that has to go.
Stop-Process -Name everytest -Force; Start-Sleep 1
Remove-Item -Recurse -Force "$HOME\.cache\everytest\builds"
Check 'an address alone' ssh://pc
