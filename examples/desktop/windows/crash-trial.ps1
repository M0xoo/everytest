param([int]$Minutes, [string]$What)
# With the page heap on, whoever touches freed memory crashes at once, and the heap knows who freed it.
$cdb = "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"
$release = (Resolve-Path ../../../target/release).Path
$env:_NT_SYMBOL_PATH = "$release;srv*C:\symbols*https://msdl.microsoft.com/download/symbols"
New-Item -ItemType Directory -Force stacks | Out-Null
$options = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\everytest-desktop.exe"
New-Item $options -Force | Out-Null
New-ItemProperty $options -Name GlobalFlag -Value 0x02000000 -PropertyType DWord -Force | Out-Null
New-ItemProperty $options -Name PageHeapFlags -Value 3 -PropertyType DWord -Force | Out-Null

function Start-One {
  if ($What -eq "stress") {
    $env:APP = (Resolve-Path build/Notes.exe).Path; $env:HAMMER = "plain"; $env:STATE = "ends"
    return Start-Process "$release\everytest-desktop.exe" -PassThru -NoNewWindow -RedirectStandardOutput out.txt -RedirectStandardError err.txt
  }
  Start-Process "$release\everytest.exe" -ArgumentList "check","--reporter=line","--repeat-each=40","--workers=4","--grep","`"double clicks`"","notes.spec.ts" -PassThru -NoNewWindow -RedirectStandardOutput out.txt -RedirectStandardError err.txt
}

$end = (Get-Date).AddMinutes($Minutes); $rounds = 0; $crashes = 0
while ((Get-Date) -lt $end -and $crashes -lt 3) {
  $rounds++
  $round = Start-One; $null = $round.Handle
  if ($rounds -eq 1) {
    Start-Sleep 4
    $plugin = Get-Process everytest-desktop | Select-Object -First 1
    & $cdb -pv -p $plugin.Id -c "!gflag; !ext.heap -p; lm m verifier; q" *> stacks/control-heap.txt
    if (-not (Select-String -Path stacks/control-heap.txt -Pattern "ENABLE_PAGE_HEAP|^[0-9a-f``]+ [0-9a-f``]+\s+verifier" -Quiet)) { Get-Content stacks/control-heap.txt | Select-String -NotMatch NatVis | Select-Object -Last 40; "the page heap is not on"; exit 1 }
    Select-String -Path stacks/control-heap.txt -Pattern "PAGE_HEAP|verifier|hpa" | ForEach-Object Line
  }
  if (-not $round.WaitForExit(180000)) { "round $rounds took 3 minutes"; Stop-Process -Name everytest-desktop -Force; $round.WaitForExit(20000) | Out-Null }
  $said = Select-String -Path out.txt,err.txt -Pattern "passed|starts," | Select-Object -Last 1
  "round ${rounds}: code $($round.ExitCode) $($said.Line)"
  foreach ($dump in Get-ChildItem C:\dumps -Filter *.dmp -ErrorAction SilentlyContinue) {
    $crashes++
    $to = "stacks/crash-$rounds-$($dump.Name).txt"
    & $cdb -z $dump.FullName -lines -c ".ecxr; .exr -1; r; kn 60; ~*kn 40; q" *> $to
    $at = Select-String -Path $to -Pattern "Attempt to \w+ (?:from|to) address ([0-9a-f``]+)" | Select-Object -First 1
    if ($at) {
      $address = $at.Matches[0].Groups[1].Value
      & $cdb -z $dump.FullName -lines -c "!ext.heap -p -a $address; !analyze -v; q" *>> $to
    }
    "crash: $to"
    Remove-Item $dump.FullName
  }
}
"SUM ${What}: $crashes crashes in $rounds rounds"
if ($rounds -lt 2 -and $crashes -eq 0) { exit 1 }
