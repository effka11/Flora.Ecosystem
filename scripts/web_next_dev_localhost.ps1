# Flora — Next.js rollback/dev against Rust flora-api :5290.
# The default local web debug task now runs the Leptos shell
# (scripts/web_dev_localhost.ps1); this script keeps the Next.js surface
# available for rollback and comparison.

$ErrorActionPreference = "Stop"

$repoRoot = (Join-Path $PSScriptRoot "..") | Resolve-Path
$webRoot = (Join-Path $repoRoot "apps\web") | Resolve-Path

& (Join-Path $repoRoot "scripts\ensure_api_localhost.ps1")
& (Join-Path $repoRoot "scripts\stop_dev_localhost.ps1") -Web

$env:FLORA_API_UPSTREAM = "http://127.0.0.1:5290"

Write-Host @"

================================================================
  Flora (Next.js rollback) -> http://localhost:3000
  API proxy -> $env:FLORA_API_UPSTREAM (Rust flora-api)
================================================================

"@

Set-Location $webRoot
npm run dev
