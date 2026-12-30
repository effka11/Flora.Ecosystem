#Requires -Version 5.1
<#
  Flora — local social web on the Leptos shell (Rust SSR + hydrate wasm)
  against the Rust flora-api :5290, plus the local messaging origin
  (social-messaging-server :3002) that the `/messages` opener frames.

  Zed task: "Flora Social Web: Debug"
  VS Code:  "Flora Social: Web Dev", "Flora: dev localhost"
  CLI:      .\scripts\web_dev_localhost.ps1
            .\scripts\web_dev_localhost.ps1 -RebuildWasm
            .\scripts\web_dev_localhost.ps1 -SkipWasm
            .\scripts\web_dev_localhost.ps1 -Check   # preflight only

  Next.js rollback/dev remains in .\scripts\web_next_dev_localhost.ps1.
#>
param(
    [switch] $RebuildWasm,
    [switch] $SkipWasm,
    [switch] $Check
)

$ErrorActionPreference = "Stop"
$root = (Split-Path $PSScriptRoot -Parent | Resolve-Path).Path

$port = 3000
$listen = "127.0.0.1:$port"
$publicOrigin = "http://localhost:$port"
$apiBase = "http://127.0.0.1:5290"
$assetsDir = Join-Path $root "artifacts\p6-1\social-assets"
$manifest = Join-Path $assetsDir "manifest.json"

$messagingPort = 3002
$messagingListen = "127.0.0.1:$messagingPort"
$messagingOrigin = "http://localhost:$messagingPort"
$messagingAssetsDir = Join-Path $root "artifacts\p6-2\chat-assets"
$messagingManifest = Join-Path $messagingAssetsDir "manifest.json"
$devWebDir = Join-Path $root "apps\web"

function Get-LatestSourceWrite {
    $sources = @(
        (Join-Path $root "apps\social_web\view\src"),
        (Join-Path $root "apps\social_web\wasm_entry"),
        (Join-Path $root "apps\_shared\ui\src"),
        (Join-Path $root "libs\flora_tokens\generated"),
        (Join-Path $root "libs\flora_tokens\src"),
        (Join-Path $root "libs\flora_trellis\src"),
        (Join-Path $root "libs\render_contracts\src")
    )
    $latest = [datetime]::MinValue
    foreach ($dir in $sources) {
        if (-not (Test-Path $dir)) { continue }
        $file = Get-ChildItem -Path $dir -Recurse -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Extension -in ".rs", ".json", ".toml" } |
            Sort-Object LastWriteTimeUtc -Descending |
            Select-Object -First 1
        if ($file -and $file.LastWriteTimeUtc -gt $latest) {
            $latest = $file.LastWriteTimeUtc
        }
    }
    return $latest
}

function Test-NeedWasmBuild {
    if ($SkipWasm) { return $false }
    if ($RebuildWasm) { return $true }
    if (-not (Test-Path $manifest)) { return $true }
    $manifestWrite = (Get-Item $manifest).LastWriteTimeUtc
    return ((Get-LatestSourceWrite) -gt $manifestWrite)
}

function Test-NeedMessagingWasmBuild {
    if ($SkipWasm) { return $false }
    if ($RebuildWasm) { return $true }
    if (-not (Test-Path $messagingManifest)) { return $true }
    $manifestWrite = (Get-Item $messagingManifest).LastWriteTimeUtc
    return ((Get-LatestSourceWrite) -gt $manifestWrite)
}

function Build-ShellWasm {
    Write-Host "Flora Leptos: building social route-group wasm (hydrate) ..."
    $tool = Join-Path $root "tools\wasm_assets.mjs"
    Push-Location $root
    try {
        & node $tool --profile release --features hydrate --route-group social --out $assetsDir
        if ($LASTEXITCODE -ne 0) {
            throw "wasm_assets.mjs failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }
}

function Build-MessagingWasm {
    Write-Host "Flora Leptos: building messaging route-group wasm (chat) ..."
    $tool = Join-Path $root "tools\wasm_assets.mjs"
    Push-Location $root
    try {
        & node $tool --profile release --features chat --route-group messaging --out $messagingAssetsDir
        if ($LASTEXITCODE -ne 0) {
            throw "wasm_assets.mjs (messaging) failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }
}

$needWasm = Test-NeedWasmBuild
if ($needWasm) {
    Build-ShellWasm
}
$needMessagingWasm = Test-NeedMessagingWasmBuild
if ($needMessagingWasm) {
    Build-MessagingWasm
}

$hasWasm = Test-Path $manifest
$hasMessagingWasm = Test-Path $messagingManifest

if ($Check) {
    Write-Host "Flora Leptos preflight:"
    Write-Host "  SHELL_LISTEN=$listen"
    Write-Host "  SHELL_PUBLIC_ORIGIN=$publicOrigin"
    Write-Host "  FLORA_API_INTERNAL_BASE=$apiBase"
    Write-Host "  SHELL_MESSAGING_ORIGIN=$messagingOrigin"
    if ($hasWasm) {
        Write-Host "  SHELL_WASM_ASSETS_DIR=$assetsDir"
    }
    else {
        Write-Host "  SHELL_WASM_ASSETS_DIR=(unset; SSR-only, wasm assets missing)"
    }
    Write-Host "  SHELL_DEV_WEB_DIR=$devWebDir"
    Write-Host "  MESSAGING_LISTEN=$messagingListen"
    if ($hasMessagingWasm) {
        Write-Host "  MESSAGING_WASM_ASSETS_DIR=$messagingAssetsDir"
    }
    else {
        Write-Host "  MESSAGING_WASM_ASSETS_DIR=(unset; /messages renders without the chat client)"
    }
    Write-Host "  next dev server: not started"
    exit 0
}

& (Join-Path $root "scripts\ensure_api_localhost.ps1")
& (Join-Path $root "scripts\stop_dev_localhost.ps1") -Web

$env:SHELL_LISTEN = $listen
$env:SHELL_PUBLIC_ORIGIN = $publicOrigin
$env:FLORA_API_INTERNAL_BASE = $apiBase
$env:SHELL_MESSAGING_ORIGIN = $messagingOrigin
$env:MESSAGING_LISTEN = $messagingListen
$env:MESSAGING_PUBLIC_ORIGIN = $messagingOrigin
if (Test-Path (Join-Path $devWebDir ".next\static")) {
    $env:SHELL_DEV_WEB_DIR = $devWebDir
}
else {
    Remove-Item Env:SHELL_DEV_WEB_DIR -ErrorAction SilentlyContinue
    Write-Warning "apps/web/.next/static is missing; local fonts and /logo-mark.svg will 404."
}
if ($hasWasm) {
    $env:SHELL_WASM_ASSETS_DIR = $assetsDir
    $assetsLabel = "on ($assetsDir)"
}
else {
    Remove-Item Env:SHELL_WASM_ASSETS_DIR -ErrorAction SilentlyContinue
    $assetsLabel = "off (SSR-only; run with -RebuildWasm for hydration)"
    Write-Warning "Wasm assets are missing and -SkipWasm is set; pages will render SSR-only."
}
if ($hasMessagingWasm) {
    $env:MESSAGING_WASM_ASSETS_DIR = $messagingAssetsDir
    $messagingAssetsLabel = "on ($messagingAssetsDir)"
}
else {
    Remove-Item Env:MESSAGING_WASM_ASSETS_DIR -ErrorAction SilentlyContinue
    $messagingAssetsLabel = "off (chat client not hydrated)"
    Write-Warning "Messaging wasm assets are missing and -SkipWasm is set; /messages renders without the chat client."
}

Write-Host "Flora messaging origin: building social-messaging-server ..."
Push-Location $root
try {
    cargo build -p social-messaging-server
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build -p social-messaging-server failed with exit code $LASTEXITCODE"
    }
}
finally {
    Pop-Location
}

$logDir = Join-Path $root "local"
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$messagingProcess = Start-Process -FilePath (Join-Path $root "target\debug\social-messaging-server.exe") `
    -WorkingDirectory $root `
    -WindowStyle Hidden `
    -PassThru `
    -RedirectStandardOutput (Join-Path $logDir "messaging-dev.out.log") `
    -RedirectStandardError (Join-Path $logDir "messaging-dev.err.log")

$deadline = (Get-Date).AddSeconds(30)
$messagingReady = $false
do {
    try {
        $health = Invoke-WebRequest -Uri "http://127.0.0.1:$messagingPort/health" -UseBasicParsing -TimeoutSec 2
        if ($health.StatusCode -eq 200) { $messagingReady = $true; break }
    }
    catch {
        # Ещё стартует.
    }
    Start-Sleep -Milliseconds 400
} while ((Get-Date) -lt $deadline)
if (-not $messagingReady) {
    Write-Warning "messaging origin did not answer /health on $messagingListen; /messages iframe may fail."
}

Write-Host @"

================================================================
  Flora Social (Leptos shell) -> $publicOrigin
  shell: Rust SSR + hydrate   assets: $assetsLabel
  messaging origin -> $messagingOrigin   assets: $messagingAssetsLabel
  API upstream -> $apiBase (Rust flora-api)
  Next.js rollback dev: .\scripts\web_next_dev_localhost.ps1
================================================================

"@

Push-Location $root
try {
    cargo run -p social-web-server
}
finally {
    Pop-Location
    if ($messagingProcess -and -not $messagingProcess.HasExited) {
        Stop-Process -Id $messagingProcess.Id -Force -ErrorAction SilentlyContinue
    }
}
