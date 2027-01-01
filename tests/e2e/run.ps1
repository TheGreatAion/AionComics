# End-to-end tests: each starts a test copy of AionComics with its own data folder and a scratch
# comics folder, drives it over its debug port, and closes it. Your library and your own AionComics
# data are never touched, and nothing is sent to Comic Vine.
#
#   .\tests\e2e\run.ps1                                  every test, on the project's release build
#   .\tests\e2e\run.ps1 -Test adding,archives            some of them
#   .\tests\e2e\run.ps1 -Exe path\to\AionComics.exe      another build
#   .\tests\e2e\run.ps1 -Lanes 1                         one at a time (four at once otherwise)
#
# Needs Node and Python. The archives and Comic Vine tests also need WinRAR (for .rar test files)
# and Rust (to build the small tool that makes .7z test files).
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\src-tauri\target\release\AionComics.exe"),
  [string[]]$Test = @("all"),
  [string]$Work = $(if ($env:AION_E2E_DIR) { $env:AION_E2E_DIR } else { Join-Path $env:TEMP "aion-e2e" }),
  # How many tests run at once, each with its own copy of the app, folder and debug port (Port and up).
  [int]$Lanes = 4,
  [int]$Port = 9333
)
$ErrorActionPreference = "Stop"
$all = @("welcome", "folders", "adding", "archives", "two-windows", "home-library", "back", "notice", "drop", "comicvine", "matcher", "versions", "replacing", "reading", "picking", "arcs", "details", "sheets", "sharing", "sharing-quit", "drive", "a11y", "a11y-light", "motion")
# The longest, started first so none is left running by itself at the end.
$long = @("a11y", "adding", "a11y-light", "matcher", "sheets", "arcs")
# These check animations and messages at set moments, so they wait for the PC to be quiet. Sharing
# opens a menu of Windows' own, which closes when another window comes in front.
$alone = @("notice", "motion", "sharing", "drive")
if ($Test -contains "all") { $Test = $all }
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $Work | Out-Null
$Work = (Resolve-Path $Work).Path
$env:AION_E2E_DIR = $Work
$env:AION_E2E_PORT = $Port

# The tests run a copy of the app under its own name, so closing test copies never closes yours.
$copy = Join-Path $Work "AionComics-e2e.exe"
Copy-Item $Exe $copy -Force

function Clean {
  Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $copy } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -and $_.CommandLine.Contains("$Work\home-") } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  # Its web view can hold the debug port a moment longer.
  for ($i = 0; $i -lt 40; $i++) {
    try { Invoke-RestMethod http://127.0.0.1:$Port/json -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 250 } catch { break }
  }
  Start-Sleep -Milliseconds 500
}

function Fixture([string]$name, [string[]]$params = @()) {
  & python -I (Join-Path $PSScriptRoot "fixtures\$name.py") @params | Out-Null
  if ($LASTEXITCODE) { throw "fixture $name failed" }
}

$mk7z = if ($env:AION_E2E_MK7Z) { $env:AION_E2E_MK7Z } else { Join-Path $Work "mk7z-target\release\mk7z.exe" }
# The small tool that makes .7z files, built once. False without WinRAR, which the same tests need.
function Mk7z {
  if (-not (Test-Path "C:\Program Files\WinRAR\Rar.exe")) { return $false }
  if (-not (Test-Path $mk7z)) {
    $env:CARGO_TARGET_DIR = Join-Path $Work "mk7z-target"
    Push-Location (Join-Path $PSScriptRoot "fixtures\mk7z")
    try { & cargo build --release --quiet } finally { Pop-Location; Remove-Item Env:CARGO_TARGET_DIR }
  }
  return $true
}
function Archives {
  if (-not (Mk7z)) { return $false }
  Fixture "archives"
  return $true
}

# One run of a test script against a fresh test copy on the home folder given.
function Run([string]$dataHome, [string]$script, [string[]]$params = @()) {
  $env:AION_TEST_HOME = $dataHome
  $env:AION_MULTI_INSTANCE = "1"
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$Port --disable-backgrounding-occluded-windows"  # a covered window would stop drawing, and its test stall
  $env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $dataHome "webview"
  $p = Start-Process $copy -PassThru
  # Each line shown as it comes (and kept, to count what failed).
  $lines = @()
  try {
    & node (Join-Path $PSScriptRoot $script) @params 2>&1 | ForEach-Object { Write-Host $_; $lines += "$_" }
    # A test in two halves counts as passed only if both got to the end.
    if ($LASTEXITCODE) { $script:stopped = $true }
  } finally { Stop-Process -Id $p.Id -ErrorAction SilentlyContinue; Clean }
  return ($lines -join "`n")
}

function Fresh([string]$name) {
  $h = Join-Path $Work "home-$name"
  if (Test-Path $h) { Remove-Item -LiteralPath $h -Recurse -Force }
  New-Item -ItemType Directory $h | Out-Null
  return $h
}

$results = [ordered]@{}

# Several at once: each lane takes the next test as it finishes one, and this script runs it on its own.
# What a test printed is shown when it ends, so two never mix.
$side = @($Test | Where-Object { $alone -notcontains $_ })
if ($Lanes -gt 1 -and $side.Count -gt 1) {
  if ($side | Where-Object { $_ -in "archives", "comicvine" }) { if (Mk7z) { $env:AION_E2E_MK7Z = $mk7z } }
  $shots = Join-Path $Work "shots"
  New-Item -ItemType Directory -Force $shots | Out-Null
  $free = [System.Collections.Generic.Queue[int]]::new()
  foreach ($n in 1..[Math]::Min($Lanes, $side.Count)) {
    $dir = Join-Path $Work "lane-$n"
    New-Item -ItemType Directory -Force $dir | Out-Null
    if (-not (Test-Path (Join-Path $dir "shots"))) { New-Item -ItemType Junction -Path (Join-Path $dir "shots") -Target $shots | Out-Null }
    $free.Enqueue($n)
  }
  $waiting = [System.Collections.Generic.Queue[string]]::new()
  @($long | Where-Object { $side -contains $_ }) + @($side | Where-Object { $long -notcontains $_ }) | ForEach-Object { $waiting.Enqueue($_) }
  $Test | ForEach-Object { $results[$_] = "did not finish" }
  $ps = (Get-Process -Id $PID).Path
  $running = @()
  $clock = [Diagnostics.Stopwatch]::StartNew()
  try {
    while ($waiting.Count -or $running) {
      while ($waiting.Count -and $free.Count) {
        $t = $waiting.Dequeue()
        $n = $free.Dequeue()
        $dir = Join-Path $Work "lane-$n"
        $log = Join-Path $dir "$t.log"
        $p = Start-Process $ps -PassThru -NoNewWindow -RedirectStandardOutput $log -RedirectStandardError "$log.err" -ArgumentList @(
          "-NoProfile", "-File", "`"$PSCommandPath`"", "-Exe", "`"$Exe`"", "-Test", $t, "-Work", "`"$dir`"", "-Lanes", 1, "-Port", ($Port + $n - 1))
        $running += [pscustomobject]@{ Test = $t; Lane = $n; Process = $p; Log = $log; Started = $clock.Elapsed }
      }
      Start-Sleep -Milliseconds 300
      foreach ($r in @($running | Where-Object { $_.Process.HasExited })) {
        $out = @(Get-Content $r.Log -Encoding UTF8)
        $end = [Array]::IndexOf($out, "== Results")
        $line = if ($end -ge 0) { $out[$end..($out.Count - 1)] | Where-Object { $_ -match "^$([regex]::Escape($r.Test))\s+(.+?)\s*$" } | Select-Object -First 1 }
        if ($line) { $results[$r.Test] = $line -replace "^\S+\s+", "" -replace "\s+$", "" }
        $out | Select-Object -First $(if ($end -ge 0) { $end } else { $out.Count }) | Write-Host
        Get-Content "$($r.Log).err" -Encoding UTF8 | Write-Host
        Write-Host ("({0}: {1}, {2:n0} s)" -f $r.Test, $results[$r.Test], ($clock.Elapsed - $r.Started).TotalSeconds)
        $running = @($running | Where-Object { $_ -ne $r })
        $free.Enqueue($r.Lane)
      }
    }
  } finally {
    # Stopped early: close what the lanes still have open.
    foreach ($r in $running) {
      Stop-Process -Id $r.Process.Id -Force -ErrorAction SilentlyContinue
      $dir = Join-Path $Work "lane-$($r.Lane)"
      Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq (Join-Path $dir "AionComics-e2e.exe") -or ($_.Name -eq "msedgewebview2.exe" -and $_.CommandLine -and $_.CommandLine.Contains("$dir\home-")) } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    }
  }
  $Test = @($Test | Where-Object { $alone -contains $_ })
}

foreach ($t in $Test) {
  Write-Host "`n== $t" -ForegroundColor Cyan
  Clean
  $h = Fresh $t
  $stopped = $false
  switch ($t) {
    "welcome" { Fixture "library"; $o = Run $h "welcome.mjs" @("folder"); $o += "`n" + (Run (Fresh "welcome-fresh") "welcome.mjs" @("fresh")) }
    "folders" { $o = Run $h "folders.mjs" }
    "adding" { Fixture "library" @("--big"); $o = Run $h "adding.mjs" @($copy) }
    "archives" {
      Fixture "library"
      if (-not (Archives)) { $results[$t] = "skipped (no WinRAR)"; continue }
      $o = Run $h "archives.mjs"
    }
    "two-windows" { Fixture "library" @("--big"); $o = Run $h "two-windows.mjs" @($copy) }
    "home-library" { Fixture "library"; $o = Run $h "home-library.mjs" }
    "back" { Fixture "library"; $o = Run $h "back.mjs" }
    "notice" { Fixture "library"; $o = Run $h "notice.mjs" }
    "drop" { Fixture "library"; $o = Run $h "drop.mjs" }
    "comicvine" {
      Fixture "library"
      if (-not (Archives)) { $results[$t] = "skipped (no WinRAR)"; continue }
      $o = Run $h "comicvine.mjs" @("nokey")
      & python -I (Join-Path $PSScriptRoot "fixtures\set_key.py") (Join-Path $h "data\library.db") | Out-Null
      $o += "`n" + (Run $h "comicvine.mjs" @("key"))
    }
    "matcher" { Fixture "library"; $o = Run $h "matcher.mjs" }
    "versions" { Fixture "library"; $o = Run $h "versions.mjs" }
    "replacing" { Fixture "library"; $o = Run $h "replacing.mjs" }
    "reading" { Fixture "library"; $o = Run $h "reading.mjs" }
    "picking" { Fixture "library"; $o = Run $h "picking.mjs" }
    "arcs" { Fixture "library"; $o = Run $h "arcs.mjs" }
    "details" { Fixture "library"; $o = Run $h "details.mjs" }
    "sheets" { Fixture "library"; $o = Run $h "sheets.mjs" }
    { $_ -in "sharing", "sharing-quit" } {
      $env:AION_REMOTE_LOCAL = "1"
      try {
        if ($t -eq "sharing") { Fixture "library"; $o = Run $h "sharing.mjs" @($copy, "first"); $o += "`n" + (Run $h "sharing.mjs" @($copy, "quit")) }
        else { $o = Run $h "sharing.mjs" @($copy, "off"); $o += "`n" + (Run (Fresh "sharing-instead") "sharing.mjs" @($copy, "instead")) }
      } finally { Remove-Item Env:AION_REMOTE_LOCAL }
    }
    "title-look" { Fixture "library"; $o = Run $h "title-look.mjs" }
    "a11y" { Fixture "library"; $o = Run $h "a11y.mjs" @("dark") }
    "a11y-light" { Fixture "library"; $o = Run $h "a11y.mjs" @("light") }
    "drive" { Fixture "library"; $o = Run $h "drive.mjs" }
    "motion" { Fixture "library"; $o = Run $h "motion.mjs" }
    "reader-look" { Fixture "library"; Fixture "look" @((Join-Path $Work "io-comics\DC\Look")); $o = Run $h "reader-look.mjs" }
    default { $results[$t] = "unknown test"; continue }
  }
  $failed = ([regex]::Matches($o, "(?m)^\s*FAIL\b")).Count
  $results[$t] = if ($failed) { "$failed FAILED" } elseif (-not $stopped -and $o -match "all passed|pictures taken") { "passed" } else { "did not finish" }
}
Clean
Write-Host "`n== Results" -ForegroundColor Cyan
$results.GetEnumerator() | ForEach-Object { "{0,-14} {1}" -f $_.Key, $_.Value }
Write-Host "Screenshots: $(Join-Path $Work 'shots')"
if ($results.Values | Where-Object { $_ -ne "passed" -and $_ -notlike "skipped*" }) { exit 1 }
