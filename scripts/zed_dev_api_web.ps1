#Requires -Version 5.1
<#
  Full local stack for Zed/Cursor: DB → Rust flora-api :5290 → Web.

  Zed task: "Flora Social Web: Debug"
  VS Code:  "Flora Social: Web Dev"
  CLI:      .\scripts\zed_dev_api_web.ps1
            .\scripts\zed_dev_api_web.ps1 -SkipDb
            .\scripts\zed_dev_api_web.ps1 -SkipApi   # web only if API already up
#>
param(
    [switch] $SkipDb,
    [switch] $SkipApi
)

$ErrorActionPreference = "Stop"
$root = (Split-Path $PSScriptRoot -Parent | Resolve-Path).Path

function Test-DockerReady {
    $previousErrorAction = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & docker info *> $null
        return ($LASTEXITCODE -eq 0)
    }
    finally {
        $ErrorActionPreference = $previousErrorAction
    }
}

function Ensure-DockerDesktop {
    if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
        throw "docker not found. Install Docker Desktop and add it to PATH."
    }
    if (Test-DockerReady) {
        return
    }

    $candidates = @()
    if ($env:ProgramFiles) {
        $candidates += (Join-Path $env:ProgramFiles "Docker\Docker\Docker Desktop.exe")
    }
    if (${env:ProgramFiles(x86)}) {
        $candidates += (Join-Path ${env:ProgramFiles(x86)} "Docker\Docker\Docker Desktop.exe")
    }
    if ($env:LOCALAPPDATA) {
        $candidates += (Join-Path $env:LOCALAPPDATA "Docker\Docker\Docker Desktop.exe")
    }
    $dockerDesktop = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($dockerDesktop) {
        Write-Host "Docker engine is not ready. Starting Docker Desktop..."
        Start-Process -FilePath $dockerDesktop | Out-Null
    } else {
        Write-Host "Docker engine is not ready. Start Docker Desktop to continue."
    }

    $deadline = (Get-Date).AddSeconds(180)
    do {
        if (Test-DockerReady) {
            Write-Host "Docker engine ready."
            return
        }
        Start-Sleep -Seconds 3
    } while ((Get-Date) -lt $deadline)

    throw "Docker engine did not become ready within 180s. Start Docker Desktop and retry."
}

function Stop-ConflictingDbContainer {
    $names = @(
        & docker ps --filter "publish=5432" --format "{{.Names}}" 2>$null |
            Where-Object { $_ -and $_ -ne "flora-local-postgres" }
    )
    foreach ($name in $names) {
        Write-Host "Flora DB: port 5432 is held by container '$name'; stopping it ..."
        & docker stop $name | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "Could not stop container '$name' holding port 5432."
        }
    }
}

function Start-FloraDb {
    Ensure-DockerDesktop
    Push-Location $root
    try {
        Stop-ConflictingDbContainer
        Write-Host "Flora DB: docker compose up -d ..."
        docker compose up -d
        if ($LASTEXITCODE -ne 0) {
            throw "docker compose up failed (is Docker Desktop running?)"
        }

        $deadline = (Get-Date).AddSeconds(90)
        do {
            $status = docker inspect -f '{{.State.Health.Status}}' flora-local-postgres 2>$null
            if ($status -eq "healthy") {
                Write-Host "PostgreSQL ready (flora-local-postgres)."
                return
            }
            if ($status -eq "unhealthy") {
                throw "flora-local-postgres is unhealthy."
            }
            Start-Sleep -Seconds 2
        } while ((Get-Date) -lt $deadline)

        throw "PostgreSQL did not become healthy in time."
    }
    finally {
        Pop-Location
    }
}

function Test-Healthy {
    param([string] $Url)
    try {
        $response = Invoke-WebRequest -Uri $Url -UseBasicParsing -TimeoutSec 2
        return ($response.StatusCode -ge 200 -and $response.StatusCode -lt 500)
    }
    catch {
        return $false
    }
}

function Ensure-RustApi {
    if (Test-Healthy "http://127.0.0.1:5290/health") {
        Write-Host "Flora API already on http://localhost:5290"
        return
    }

    Write-Host "Starting flora-api in a new window (first cargo build may take a while) ..."
    Start-Process -FilePath "powershell.exe" `
        -ArgumentList @(
            "-NoProfile", "-ExecutionPolicy", "Bypass",
            "-File", (Join-Path $PSScriptRoot "run_rust_gateway_localhost.ps1")
        ) `
        -WorkingDirectory $root `
        -WindowStyle Normal

    $deadline = (Get-Date).AddSeconds(300)
    do {
        if (Test-Healthy "http://127.0.0.1:5290/health") {
            Write-Host "flora-api ready at http://localhost:5290"
            return
        }
        Start-Sleep -Seconds 3
    } while ((Get-Date) -lt $deadline)

    throw "flora-api did not become ready on :5290 within 300s. Check the cargo window."
}

Write-Host @"

================================================================
  Flora local: DB + Rust API :5290 + Web
================================================================

"@

if (-not $SkipDb) {
    Start-FloraDb
}

& (Join-Path $PSScriptRoot "stop_dev_localhost.ps1") -Api -Web

# Shared JWT before API starts
$null = & (Join-Path $PSScriptRoot "ensure_shared_dev_jwt.ps1")

if (-not $SkipApi) {
    Ensure-RustApi
}

& (Join-Path $PSScriptRoot "web_dev_localhost.ps1")
