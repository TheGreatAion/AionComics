# End-to-end tests: each starts a test copy of AionComics with its own data folder and a scratch
# comics folder, drives it over its debug port, and closes it. Your library and your own AionComics
# data are never touched, and nothing is sent to Comic Vine.
#
#   .\tests\e2e\run.ps1                                  every test, on the project's release build
#   .\tests\e2e\run.ps1 -Test adding,archives            some of them
#   .\tests\e2e\run.ps1 -Exe path\to\AionComics.exe      another build
#
# Needs Node and Python. The archives and Comic Vine tests also need WinRAR (for .rar test files)
# and Rust (to build the small tool that makes .7z test files).
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\src-tauri\target\release\AionComics.exe"),
  [string[]]$Test = @("all"),
  [string]$Work = $(if ($env:AION_E2E_DIR) { $env:AION_E2E_DIR } else { Join-Path $env:TEMP "aion-e2e" })
)
$ErrorActionPreference = "Stop"
$all = @("welcome", "folders", "adding", "archives", "two-windows", "home-library", "notice", "drop", "comicvine", "matcher", "versions", "picking", "arcs", "details", "sheets", "a11y", "motion")
if ($Test -contains "all") { $Test = $all }
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $Work | Out-Null
$env:AION_E2E_DIR = $Work

# The tests run a copy of the app under its own name, so closing test copies never closes yours.
$copy = Join-Path $Work "AionComics-e2e.exe"
Copy-Item $Exe $copy -Force

function Clean {
  Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $copy } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($Work) } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  # Its web view can hold the debug port a moment longer.
  for ($i = 0; $i -lt 40; $i++) {
    try { Invoke-RestMethod http://127.0.0.1:9333/json -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 250 } catch { break }
  }
  Start-Sleep -Milliseconds 500
}

function Fixture([string]$name, [string[]]$params = @()) {
  & python -I (Join-Path $PSScriptRoot "fixtures\$name.py") @params | Out-Null
  if ($LASTEXITCODE) { throw "fixture $name failed" }
}

$mk7z = Join-Path $Work "mk7z-target\release\mk7z.exe"
function Archives {
  if (-not (Test-Path "C:\Program Files\WinRAR\Rar.exe")) { return $false }
  if (-not (Test-Path $mk7z)) {
    $env:CARGO_TARGET_DIR = Join-Path $Work "mk7z-target"
    Push-Location (Join-Path $PSScriptRoot "fixtures\mk7z")
    try { & cargo build --release --quiet } finally { Pop-Location; Remove-Item Env:CARGO_TARGET_DIR }
  }
  Fixture "archives"
  return $true
}

# One run of a test script against a fresh test copy on the home folder given.
function Run([string]$dataHome, [string]$script, [string[]]$params = @()) {
  $env:AION_TEST_HOME = $dataHome
  $env:AION_MULTI_INSTANCE = "1"
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9333"
  $env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $dataHome "webview"
  $p = Start-Process $copy -PassThru
  # Each line shown as it comes (and kept, to count what failed).
  $lines = @()
  try { & node (Join-Path $PSScriptRoot $script) @params 2>&1 | ForEach-Object { Write-Host $_; $lines += "$_" } } finally { Stop-Process -Id $p.Id -ErrorAction SilentlyContinue; Clean }
  return ($lines -join "`n")
}

function Fresh([string]$name) {
  $h = Join-Path $Work "home-$name"
  if (Test-Path $h) { Remove-Item -LiteralPath $h -Recurse -Force }
  New-Item -ItemType Directory $h | Out-Null
  return $h
}

$results = [ordered]@{}
foreach ($t in $Test) {
  Write-Host "`n== $t" -ForegroundColor Cyan
  Clean
  $h = Fresh $t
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
    "picking" { Fixture "library"; $o = Run $h "picking.mjs" }
    "arcs" { Fixture "library"; $o = Run $h "arcs.mjs" }
    "details" { Fixture "library"; $o = Run $h "details.mjs" }
    "sheets" { Fixture "library"; $o = Run $h "sheets.mjs" }
    "title-look" { Fixture "library"; $o = Run $h "title-look.mjs" }
    "a11y" { Fixture "library"; $o = Run $h "a11y.mjs" }
    "motion" { Fixture "library"; $o = Run $h "motion.mjs" }
    "reader-look" { Fixture "library"; Fixture "look" @((Join-Path $Work "io-comics\DC\Look")); $o = Run $h "reader-look.mjs" }
    default { $results[$t] = "unknown test"; continue }
  }
  $failed = ([regex]::Matches($o, "(?m)^\s*FAIL\b")).Count
  $results[$t] = if ($failed) { "$failed FAILED" } elseif ($o -match "all passed") { "passed" } else { "did not finish" }
}
Clean
Write-Host "`n== Results" -ForegroundColor Cyan
$results.GetEnumerator() | ForEach-Object { "{0,-14} {1}" -f $_.Key, $_.Value }
Write-Host "Screenshots: $(Join-Path $Work 'shots')"
if ($results.Values | Where-Object { $_ -ne "passed" -and $_ -notlike "skipped*" }) { exit 1 }
