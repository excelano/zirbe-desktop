# The Microsoft Store screenshots of Zirbe. `shots-winstore` runs this once per
# listing language after a release build with the `screenshot` feature, whose
# ZIRBE_SCREENSHOT variables size the window, open a conversation and save the
# frame. By hand on the Windows machine:
#
#     cargo build --release -p zirbe --features screenshot
#     powershell -ExecutionPolicy Bypass -File packaging\windows\shots.ps1 -Lang en
#
# Author: David M. Anderson
# Built with AI assistance (Claude, Anthropic)

[CmdletBinding()]
param(
    [string] $OutDir,
    [ValidateSet('en')]
    [string] $Lang = 'en'
)

$ErrorActionPreference = 'Stop'

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$exe = Join-Path $target 'release\zirbe.exe'
if (-not (Test-Path $exe)) { Write-Error "shots.ps1: no $exe; build it with --features screenshot" }
if (-not $OutDir) { $OutDir = Join-Path $root 'dist\screenshots' }
$OutDir = Join-Path $OutDir 'en-US'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$shots = [ordered]@{
    '01-hike'       = 'Saturday hike'
    '02-newsletter' = 'Trail notes: December'
    '03-voice'      = 'Visiting Munich'
    '04-invitation' = 'Quarterly planning'
    '05-invoice'    = 'Invoice 2026-114'
}

$env:ZIRBE_SCREENSHOT_SIZE = '1366x768'
$env:ZIRBE_SCREENSHOT_DELAY = '4'
$taken = 0
foreach ($name in $shots.Keys) {
    $out = Join-Path $OutDir "$name.png"
    if (Test-Path $out) { Remove-Item $out -Force }
    $env:ZIRBE_SCREENSHOT = $out
    $env:ZIRBE_SCREENSHOT_OPEN = $shots[$name]
    Write-Host "shots.ps1: $name"
    $app = Start-Process $exe -ArgumentList '--demo' -PassThru
    if (-not $app.WaitForExit(60000)) {
        $app | Stop-Process -Force
        Write-Error "shots.ps1: $name did not close within a minute"
    }
    if (-not (Test-Path $out)) { Write-Error "shots.ps1: $name wrote no $out" }
    $taken++
}
Write-Host "shots.ps1: $taken shot(s) in $OutDir"
