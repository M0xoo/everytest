# Installs EveryTest on Windows, or updates it:
#
#   irm https://everytest.dev/install.ps1 | iex
#
# These variables change what it does:
#
#   EVERYTEST_VERSION         what to install: a version such as 0.1.0, `latest`, or `preview`, which is what you get if not set
#   EVERYTEST_INSTALL         where to: the programs go into its folder `bin`; .everytest in your user folder if not set
#   EVERYTEST_STUDIO          set to 1 to install the app EveryTest Studio too; run it again so to update both
#   EVERYTEST_NO_MODIFY_PATH  set to 1 to leave your PATH alone
#   EVERYTEST_DOWNLOADS       where the releases are, for a copy of your own: an address, or a folder
#   HTTPS_PROXY, NO_PROXY     the proxy of your company, and what does not need it
#
# To uninstall: delete .everytest in your user folder, and take its `bin` out of your PATH. Studio is also in the Start menu:
# right-click it there, open its location and delete it.

function Install-EveryTest {
  $ErrorActionPreference = 'Stop'
  # Windows PowerShell draws its progress bar so often that a download takes many times as long.
  $ProgressPreference = 'SilentlyContinue'
  function fail($why) { throw "everytest was not installed: $why" }

  # PowerShell 7 reads these variables itself, Windows PowerShell does not.
  function proxy_for([uri]$url) {
    $proxy = [Environment]::GetEnvironmentVariable("$($url.Scheme)_PROXY")
    if (-not $proxy -or $url.IsLoopback -or $PSVersionTable.PSVersion.Major -ge 6) { return @{} }
    foreach ($name in "$env:NO_PROXY" -split ',') {
      $name = $name.Trim()
      if ($name -eq '*' -or ($name -and ".$($url.Host)" -like "*.$($name.TrimStart('*.'))")) { return @{} }
    }
    if ($proxy -notmatch '://') { $proxy = "http://$proxy" }
    $user, $password = ([uri]$proxy).UserInfo -split ':', 2 | ForEach-Object { [uri]::UnescapeDataString($_) }
    if (-not $user) { return @{ Proxy = $proxy } }
    $secret = New-Object Security.SecureString
    "$password".ToCharArray() | ForEach-Object { $secret.AppendChar($_) }
    @{ Proxy = $proxy; ProxyCredential = New-Object Management.Automation.PSCredential $user, $secret }
  }

  function download($url, $file) {
    if ($url -notmatch '^https?://') {
      try { return Copy-Item $url $file } catch { fail "cannot copy ${url}: $($_.Exception.Message)" }
    }
    $proxy = proxy_for $url
    foreach ($left in 2, 1, 0) {
      try { return Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $file @proxy } catch {
        if (-not $left) { fail "cannot download ${url}: $($_.Exception.Message)" }
        Start-Sleep -Seconds 1
      }
    }
  }

  # Downloads an archive, and unpacks it if it is what SHA256SUMS says.
  function fetch($archive) {
    Write-Host "Downloading $archive from $from"
    download "$from/$archive.tar.gz" "$draft\$archive.tar.gz"
    $line = Get-Content "$draft\SHA256SUMS" | Where-Object { ($_ -split '\s+')[1] -eq "$archive.tar.gz" }
    if (-not $line) { fail "$from/SHA256SUMS does not list $archive.tar.gz" }
    if ((Get-FileHash -Algorithm SHA256 "$draft\$archive.tar.gz").Hash -ne ($line -split '\s+')[0]) {
      fail "the download of $archive.tar.gz is damaged; try again"
    }
    & "$env:SystemRoot\System32\tar.exe" -xzf "$draft\$archive.tar.gz" -C $draft
    if ($LASTEXITCODE) { fail "cannot unpack $archive.tar.gz" }
  }

  # Adds a folder to the PATH of the user, and keeps the variables that are written in it.
  function put_on_path($folder) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
    try {
      $before = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
      $all = "$([Environment]::ExpandEnvironmentVariables($before));$([Environment]::GetEnvironmentVariable('Path', 'Machine'))"
      if (($all -split ';') -contains $folder) { return }
      $key.SetValue('Path', (@($folder) + @($before -split ';' | Where-Object { $_ }) -join ';'), 'ExpandString')
    } finally { $key.Close() }
    # Setting any variable tells the programs that run to read them again.
    [Environment]::SetEnvironmentVariable('EVERYTEST_INSTALLED', '1', 'User')
    [Environment]::SetEnvironmentVariable('EVERYTEST_INSTALLED', $null, 'User')
  }

  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
  # A 32-bit PowerShell names the processor of the computer only in the first.
  $processor = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
  $name = switch ($processor) {
    'AMD64' { 'everytest-windows-x86_64' }
    'ARM64' { 'everytest-windows-arm64' }
    default { fail "there is no build for $processor processors yet" }
  }
  $studio = if ($env:EVERYTEST_STUDIO -eq '1') { $name -replace '^everytest', 'everytest-studio' }
  $downloads = if ($env:EVERYTEST_DOWNLOADS) { $env:EVERYTEST_DOWNLOADS } else { 'https://github.com/M0xoo/everytest/releases' }
  # Until the release there are only previews. Then this is `latest`.
  $wanted = if ($env:EVERYTEST_VERSION) { $env:EVERYTEST_VERSION } else { 'preview' }
  $from = switch ($wanted) {
    'preview' { "$downloads/download/preview" }
    'latest' { "$downloads/latest/download" }
    { $_ -like '*-preview.*' } { "$downloads/download/preview"; break }
    default { "$downloads/download/v$($wanted -replace '^v')" }
  }
  $install = if ($env:EVERYTEST_INSTALL) { $env:EVERYTEST_INSTALL } else { Join-Path $env:USERPROFILE '.everytest' }
  $bin = Join-Path $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($install) 'bin'

  # Next to where it goes, so that every program is put in place in one step.
  $draft = Join-Path $bin ".install.$PID"
  try { $null = New-Item -ItemType Directory -Force $draft } catch { fail "cannot write to $bin" }
  try {
    download "$from/SHA256SUMS" "$draft\SHA256SUMS"
    # Only the newest preview is kept.
    if ($wanted -like '*-preview.*' -and -not (Select-String -Quiet "^# .* commit $($wanted -replace '.*\.') " "$draft\SHA256SUMS")) {
      fail "a newer preview took the place of $wanted; update EveryTest"
    }
    fetch $name
    if ($studio) { fetch $studio }
    try { $version = & "$draft\$name\everytest.exe" --version } catch { fail "it does not run on this computer: $($_.Exception.Message)" }
    if ($LASTEXITCODE) { fail 'it does not run on this computer' }
    # A preview says there which commit it is.
    $about = @(Get-Content "$draft\SHA256SUMS") -match '^# ' -replace '^# '

    # `everytest` comes last: once it is new, so are its plugins. Windows lets a program that runs be moved, but not replaced.
    $null = New-Item -ItemType Directory "$draft\old"
    $files = @(if ($studio) { Get-Item "$draft\$studio\everytest-studio.exe" }) + @(Get-ChildItem "$draft\$name")
    foreach ($file in $files | Sort-Object { $_.Name -eq 'everytest.exe' }) {
      $old = Join-Path $bin $file.Name
      try {
        if (Test-Path $old) { Move-Item $old "$draft\old" }
        Move-Item $file.FullName $old
      } catch { fail "cannot write $old`: $($_.Exception.Message)" }
    }
  } finally {
    # What still runs stays until the next time.
    Get-ChildItem $bin -Force -Filter '.install.*' | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
  }

  $plugins = Get-ChildItem $bin -Filter 'everytest-*.exe' | ForEach-Object { $_.BaseName -replace '^everytest-' } | Where-Object { $_ -ne 'studio' }
  Write-Host "Installed $version in $bin, with the plugins $($plugins -join ', ')"
  $about | ForEach-Object { Write-Host $_ }
  if ($studio) {
    $entry = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs', 'Create')) 'EveryTest Studio.lnk'))
    $entry.TargetPath = Join-Path $bin 'everytest-studio.exe'
    $entry.Save()
    Write-Host 'Installed EveryTest Studio, which is in the Start menu. In a project, everytest check --ui opens it.'
  }
  $here = ($env:Path -split ';') -contains $bin
  if ($env:EVERYTEST_NO_MODIFY_PATH -eq '1') {
    if (-not $here) { Write-Host "Put this folder on your PATH: $bin" }
  } else {
    # Also when it is on the PATH here: that can be this terminal alone.
    put_on_path $bin
    if (-not $here) { $env:Path = "$bin;$env:Path" }
    Write-Host 'It is on your PATH, here and in new terminals.'
  }
  # Until the release the guide is only there.
  Write-Host 'How to begin: https://github.com/M0xoo/everytest/blob/main/site/docs/getting-started.md#write-a-first-test'
}

# The last line, so that a download that was cut does nothing.
Install-EveryTest
