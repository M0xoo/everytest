param([int]$Minutes, [string]$What, [int]$Repeat)
# With the page heap there was no crash in 7000 tests. `light` only has the heap remember who took and who freed each block.
$cdb = "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"
$release = (Resolve-Path ../../../target/release).Path
$env:_NT_SYMBOL_PATH = "$release;srv*C:\symbols*https://msdl.microsoft.com/download/symbols"
New-Item -ItemType Directory -Force stacks | Out-Null
$options = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\everytest-desktop.exe"
New-Item $options -Force | Out-Null
if ($What -like "heap*") {
  New-ItemProperty $options -Name GlobalFlag -Value 0x02000000 -PropertyType DWord -Force | Out-Null
  New-ItemProperty $options -Name PageHeapFlags -Value 3 -PropertyType DWord -Force | Out-Null
} else {
  New-ItemProperty $options -Name GlobalFlag -Value 0x00001000 -PropertyType DWord -Force | Out-Null
}

# A plugin that reads what it freed: with the page heap this has to crash, and the heap has to say who freed it.
$env:FREED = "1"
$wrong = Start-Process "$release\everytest-desktop.exe" -PassThru -NoNewWindow -RedirectStandardOutput freed.txt -RedirectStandardError err.txt
$null = $wrong.Handle
if (-not $wrong.WaitForExit(60000)) { "the control did not end"; exit 1 }
Remove-Item Env:FREED
Get-Content freed.txt
$address = (@(Get-Content freed.txt)[0] -replace "^0x", "")
foreach ($try in 1..30) {
  $dump = Get-ChildItem C:\dumps -Filter *.dmp -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($dump) { break }
  Start-Sleep 1
}
if (-not $dump) { "the control left no dump, code $($wrong.ExitCode)"; exit 1 }
& $cdb -z $dump.FullName -lines -c "!ext.heap -p -a $address; q" *> stacks/control-freed.txt
Remove-Item $dump.FullName
Get-Content stacks/control-freed.txt | Select-String -NotMatch NatVis | Select-Object -Last 30 | ForEach-Object Line
if ($What -like "heap*") {
  if (Select-String -Path freed.txt -Pattern "alive" -Quiet) { "the page heap is not on"; exit 1 }
  if (-not (Select-String -Path stacks/control-freed.txt -Pattern "everytest_desktop!" -Quiet)) { "the heap does not say who freed it"; exit 1 }
}

function Start-One {
  if ($What -eq "stress") {
    $env:APP = (Resolve-Path build/Notes.exe).Path; $env:HAMMER = "plain"; $env:STATE = "ends"
    return Start-Process "$release\everytest-desktop.exe" -PassThru -NoNewWindow -RedirectStandardOutput out.txt -RedirectStandardError err.txt
  }
  Start-Process "$release\everytest.exe" -ArgumentList "check","--reporter=line","--repeat-each=$Repeat","--workers=4","--grep","`"double clicks`"","notes.spec.ts" -PassThru -NoNewWindow -RedirectStandardOutput out.txt -RedirectStandardError err.txt
}

$end = (Get-Date).AddMinutes($Minutes); $rounds = 0; $crashes = 0
while ((Get-Date) -lt $end -and $crashes -lt 3) {
  $rounds++
  $round = Start-One; $null = $round.Handle
  if ($rounds -eq 1) {
    Start-Sleep 4
    $plugin = Get-Process everytest-desktop | Select-Object -First 1
    & $cdb -pv -p $plugin.Id -c "uf uiautomationcore!MsaaPatternProxy<IAnnotationProvider>::Release; uf uiautomationcore!UiaNode::~UiaNode; q" *> stacks/control-code.txt
  }
  if (-not $round.WaitForExit(180000)) { "round $rounds took 3 minutes"; Stop-Process -Name everytest-desktop -Force; $round.WaitForExit(20000) | Out-Null }
  $said = Select-String -Path out.txt,err.txt -Pattern "passed|starts," | Select-Object -Last 1
  "round ${rounds}: code $($round.ExitCode) $($said.Line)"
  foreach ($dump in Get-ChildItem C:\dumps -Filter *.dmp -ErrorAction SilentlyContinue) {
    $crashes++
    $to = "stacks/crash-$rounds-$($dump.Name).txt"
    & $cdb -z $dump.FullName -lines -c ".ecxr; .exr -1; r; kn 60; ~*kn 40; q" *> $to
    $rcx = (Select-String -Path $to -Pattern "rcx=([0-9a-f]+)" | Select-Object -First 1).Matches[0].Groups[1].Value
    $rdi = (Select-String -Path $to -Pattern "rdi=([0-9a-f]+)" | Select-Object -First 1).Matches[0].Groups[1].Value
    # The dead object, what holds it, and who else still points to it.
    & $cdb -z $dump.FullName -lines -c "dps $rcx-40 L20; !ext.heap -p -a $rcx; !ext.heap -x $rcx; dps $rdi-20 L20; !ext.heap -p -a $rdi; .foreach /pS 0 (place { s -[1]q 0 L?0x7fffffffffff $rcx }) { .echo pointer at; dps place-20 L8; !ext.heap -p -a place }; q" *>> $to
    "crash: $to"
    Remove-Item $dump.FullName
  }
}
"SUM ${What}: $crashes crashes in $rounds rounds"
if ($rounds -lt 2 -and $crashes -eq 0) { exit 1 }
