# Full deploy: Next.js standalone to VPS (one SSH tarball). API: scripts/deploy_flora_api.ps1 (Rust flora-api).
# Usage:
#   .\scripts\deploy.ps1                    # prompts for VPS IP, then SSH key path (user: root)
#   .\scripts\deploy.ps1 -SkipBuild
#   .\scripts\deploy.ps1 -ApiUpstreamUrl "http://127.0.0.1:5290"
#   .\scripts\deploy.ps1 -CertbotEmail "you@mail.com"   # optional: LE on VPS (origin.* + apex Www + gov.*)
#   .\scripts\deploy.ps1 -AllowedClientIps "1.2.3.4"   # unused (public origins are not IP-locked)
#
# Public site: https://social.<Domain> (CDN). Apex https://<Domain> is apps/www (health + stub). gov.<Domain> → :3001.
# Browsers call /api/* same-origin on https://<PublicSubdomain>.<Domain> (Next proxy). Override with -PublicApiBaseUrl for cross-origin API.
# Windows: scp tarball then ssh (avoids broken cmd pipe to ssh). Non-Windows: tar | ssh in one shot.
param(
    [string] $Server = "",
    [string] $User = "root",
    [string] $IdentityFile = "",
    [string] $RemotePath = "/opt/flora-ecosystem/runtime/web",
    [string] $Domain = "flora-s.net",
    [string] $PublicSubdomain = "social",
    # Next.js proxies /api to the Rust flora-api host.
    [string] $ApiUpstreamUrl = "http://127.0.0.1:5290",
    [string] $PublicApiBaseUrl = "",
    [string] $CertbotEmail = "",
    [string] $AllowedClientIps = "",
    [switch] $SkipBuild
)

$ErrorActionPreference = "Stop"

function Resolve-FloraSshKeyPath {
    param([string] $RawPath)
    $path = $RawPath.Trim().Trim('"')
    if ([string]::IsNullOrWhiteSpace($path)) { return "" }
    if ($path.StartsWith("~")) {
        $path = Join-Path $env:USERPROFILE $path.Substring(1).TrimStart("\", "/")
    }
    return $path
}

if ([string]::IsNullOrWhiteSpace($Server)) {
    $Server = $env:FLORA_DEPLOY_HOST
}
if ([string]::IsNullOrWhiteSpace($Server)) {
    $Server = (Read-Host "VPS IP or hostname").Trim()
}
if ([string]::IsNullOrWhiteSpace($Server)) {
    throw "Server host required: pass -Server <host>, set FLORA_DEPLOY_HOST, or enter at prompt."
}

if ([string]::IsNullOrWhiteSpace($IdentityFile)) {
    $IdentityFile = $env:FLORA_SSH_KEY
}
if ([string]::IsNullOrWhiteSpace($IdentityFile)) {
    $defaultKey = Join-Path $env:USERPROFILE ".ssh\id_ed25519_flora"
    $hint = if (Test-Path -LiteralPath $defaultKey) { " [Enter = $defaultKey]" } else { "" }
    $IdentityFile = Resolve-FloraSshKeyPath (Read-Host "Path to SSH private key$hint")
    if ([string]::IsNullOrWhiteSpace($IdentityFile) -and (Test-Path -LiteralPath $defaultKey)) {
        $IdentityFile = $defaultKey
    }
} else {
    $IdentityFile = Resolve-FloraSshKeyPath $IdentityFile
}

Write-Host "Deploy target: ${User}@${Server}"
if (-not [string]::IsNullOrWhiteSpace($IdentityFile) -and (-not (Test-Path -LiteralPath $IdentityFile))) {
    Write-Warning "SSH key file not found: $IdentityFile (password fallback will apply)."
} elseif (-not [string]::IsNullOrWhiteSpace($IdentityFile)) {
    Write-Host "SSH key: $IdentityFile"
}

$WebRoot = Split-Path $PSScriptRoot -Parent
$RepoRoot = (Resolve-Path (Join-Path $WebRoot "..\..")).Path
& node (Join-Path $RepoRoot "scripts\sync_version.mjs")
Set-Location $WebRoot

$resolvedPublic = $PublicApiBaseUrl.Trim().TrimEnd("/")
if (-not [string]::IsNullOrWhiteSpace($resolvedPublic)) {
    throw "-PublicApiBaseUrl is incompatible with host-only HttpOnly auth/media cookies. Keep Web API same-origin (including SSE)."
}
Remove-Item Env:NEXT_PUBLIC_API_BASE_URL -ErrorAction SilentlyContinue
Remove-Item Env:NEXT_PUBLIC_REALTIME_API_BASE_URL -ErrorAction SilentlyContinue
Write-Host ('NEXT_PUBLIC_API_BASE_URL=(same-origin); browser calls /api/* on https://' + $PublicSubdomain + '.' + $Domain)
Write-Host "NEXT_PUBLIC_REALTIME_API_BASE_URL=(unset; SSE same-origin via Cloudflare)"

$resolvedAllowIps = $AllowedClientIps.Trim()
if ($resolvedAllowIps -eq "-") {
    $resolvedAllowIps = ""
    Write-Host 'nginx allow-list disabled (dash).'
} elseif ([string]::IsNullOrWhiteSpace($resolvedAllowIps)) {
    Write-Host 'nginx allow-list: off (AllowedClientIps is unused; apex/gov/social stay public).'
} else {
    Write-Host ('nginx allow-list ignored (public origins): ' + $resolvedAllowIps)
}

$nm = Join-Path $WebRoot "node_modules"
$haveNext = Test-Path (Join-Path $nm "next\package.json")
$haveTsx = Test-Path (Join-Path $nm "tsx\package.json")
if (-not $haveNext -or -not $haveTsx) {
    Write-Host "node_modules missing or incomplete - running npm install..."
    if (Test-Path (Join-Path $WebRoot "package-lock.json")) {
        npm ci
    } else {
        npm install
    }
}

$versionManifestPath = Join-Path $RepoRoot "version"
if (-not (Test-Path -LiteralPath $versionManifestPath)) {
    throw "Missing version at repo root. Run: npm run version:sync"
}
. (Join-Path $RepoRoot "scripts\mobile_flora_version.ps1")
$env:NEXT_PUBLIC_APP_VERSION = Get-FloraSocialVersion $RepoRoot
$env:NEXT_PUBLIC_ECOSYSTEM_VERSION = Get-FloraEcosystemVersion $RepoRoot
Write-Host "NEXT_PUBLIC_APP_VERSION=$($env:NEXT_PUBLIC_APP_VERSION)"
Write-Host "NEXT_PUBLIC_ECOSYSTEM_VERSION=$($env:NEXT_PUBLIC_ECOSYSTEM_VERSION)"

# nginx ?b= and the inline cache-bust script in layout.tsx must share one id.
# SkipBuild reuses the id baked into the previous next build — a fresh timestamp
# here causes an infinite login redirect loop (nginx vs HTML disagree).
$buildIdMarker = Join-Path $WebRoot ".next\flora-web-build-id"
if ($SkipBuild) {
    if (-not (Test-Path -LiteralPath $buildIdMarker)) {
        throw "SkipBuild requires $buildIdMarker from a prior full build. Re-run without -SkipBuild."
    }
    $webBuildId = (Get-Content -LiteralPath $buildIdMarker -Raw).Trim()
    if ([string]::IsNullOrWhiteSpace($webBuildId)) {
        throw "Empty build id in $buildIdMarker. Re-run without -SkipBuild."
    }
} else {
    $webBuildId = (Get-Date -Format "yyyyMMddHHmmss")
    try {
        Push-Location $RepoRoot
        $gitHead = (& git rev-parse --short HEAD 2>$null)
        if ($LASTEXITCODE -eq 0 -and $gitHead) {
            $webBuildId = "$($gitHead.Trim())-$((Get-Date -Format 'yyyyMMddHHmmss'))"
        }
        Pop-Location
    } catch {
        if ((Get-Location).Path -eq $RepoRoot) { Pop-Location }
    }
}
$env:NEXT_PUBLIC_BUILD_ID = $webBuildId
Write-Host "WEB_BUILD_ID=$webBuildId"
Write-Host ('CDN without purge: open https://' + $PublicSubdomain + '.' + $Domain + '/login?b=' + $webBuildId)

if (-not $SkipBuild) {
    Write-Host "npm run build..."
    npm run build
    New-Item -ItemType Directory -Path (Split-Path -Parent $buildIdMarker) -Force | Out-Null
    [System.IO.File]::WriteAllText($buildIdMarker, $webBuildId)
} else {
    Write-Host "Skipping build (-SkipBuild); reusing baked WEB_BUILD_ID."
}

npm run prepare:standalone

function Resolve-StandaloneDir {
    param([string] $WebRoot)
    $candidates = @(
        (Join-Path $WebRoot ".next\standalone"),
        (Join-Path $WebRoot ".next\standalone\apps\web")
    )
    foreach ($dir in $candidates) {
        if (Test-Path (Join-Path $dir "server.js")) { return $dir }
    }
    return $candidates[0]
}

$Standalone = Resolve-StandaloneDir -WebRoot (Get-Location)
if (-not (Test-Path "$Standalone\server.js")) { throw "Missing $Standalone\server.js" }

$ts = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()

function New-SshTransportOpts {
    param([string] $IdentityKey)
    $parts = @(
        "-o", "BatchMode=no",
        "-o", "PreferredAuthentications=publickey,password,keyboard-interactive"
    )
    if ($IdentityKey -and (Test-Path -LiteralPath $IdentityKey)) {
        $parts += @("-i", $IdentityKey)
    }
    return $parts
}

function Expand-ToUnixLfFile {
    param([string] $SourcePath, [string] $StagingPath)
    $bytes = [System.IO.File]::ReadAllBytes($SourcePath)
    $offset = 0
    if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
        $offset = 3
    } elseif ($bytes.Length -ge 2 -and $bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE) {
        $offset = 2
    }
    if ($offset -ge $bytes.Length) { throw "File is empty after BOM strip: $SourcePath" }

    $text = [System.Text.Encoding]::UTF8.GetString($bytes, $offset, $bytes.Length - $offset)
    $text = ($text -replace "`r`n", "`n") -replace "`r", "`n"

    $enc = New-Object System.Text.UTF8Encoding $false
    [System.IO.File]::WriteAllText($StagingPath, $text, $enc)

    return $StagingPath
}

$stageDir = Join-Path $env:TEMP "flora-deploy-stage-$ts"
$tarballPath = Join-Path $env:TEMP "flora-deploy-$ts.tgz"
$deployOnWindows = ($true -eq $IsWindows) -or (($null -eq $IsWindows) -and ($env:OS -eq "Windows_NT"))
try {
    New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

    foreach ($deployArg in @( $RemotePath, $Domain, $ApiUpstreamUrl, $CertbotEmail, $resolvedAllowIps, $PublicSubdomain, $webBuildId )) {
        if ($deployArg -match '[\x00-\x08\x0B\x0C\x0E-\x1F]') {
            throw "Bootstrap args must not contain control characters."
        }
    }

    $utf8NoBom = New-Object System.Text.UTF8Encoding $false
    $argsPath = Join-Path $stageDir "args.txt"
    $certLine = $CertbotEmail.Trim()
    [System.IO.File]::WriteAllText(
        $argsPath,
        ($RemotePath, $Domain, $ApiUpstreamUrl, $certLine, $resolvedAllowIps, $PublicSubdomain, $webBuildId) -join "`n",
        $utf8NoBom
    )

    $bootstrapSrc = Join-Path $PSScriptRoot "remote_bootstrap_flora_web.sh"
    if (-not (Test-Path -LiteralPath $bootstrapSrc)) { throw "Missing $bootstrapSrc" }
    $null = Expand-ToUnixLfFile -SourcePath $bootstrapSrc -StagingPath (Join-Path $stageDir "bootstrap.sh")

    $payloadInstallSrc = Join-Path $PSScriptRoot "remote_deploy_payload_install.sh"
    if (-not (Test-Path -LiteralPath $payloadInstallSrc)) { throw "Missing $payloadInstallSrc" }
    $null = Expand-ToUnixLfFile -SourcePath $payloadInstallSrc -StagingPath (Join-Path $stageDir "remote_deploy_payload_install.sh")

    $wwwSrc = Join-Path $RepoRoot "apps\www\public"
    if (-not (Test-Path -LiteralPath $wwwSrc)) { throw "Missing $wwwSrc" }
    $wwwDest = Join-Path $stageDir "www"
    New-Item -ItemType Directory -Path $wwwDest -Force | Out-Null
    Get-ChildItem -LiteralPath $wwwSrc -Force | Copy-Item -Destination $wwwDest -Recurse -Force

    $webDest = Join-Path $stageDir "web"
    New-Item -ItemType Directory -Path $webDest -Force | Out-Null
    Get-ChildItem -LiteralPath $Standalone -Force | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination $webDest -Recurse -Force
    }

    $sshExe = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @("-l", $User, $Server)
    $remoteCmd = ('set -euo pipefail; export TS={0}; mkdir -p /tmp/flora-d-$TS; tar -xzf - -C /tmp/flora-d-$TS; bash /tmp/flora-d-$TS/remote_deploy_payload_install.sh' -f $ts)

    $tarCandidates = @(Get-Command -Name tar -CommandType Application -ErrorAction Stop)
    $systemTar = $tarCandidates |
        Where-Object { $_.Path -like (Join-Path $env:SystemRoot "System32\tar.exe") } |
        Select-Object -First 1
    $tarPath = if ($systemTar) { $systemTar.Path } else { $tarCandidates[0].Path }

    Write-Host "Deploying payload to server..."
    if ($deployOnWindows) {
        Remove-Item -LiteralPath $tarballPath -Force -ErrorAction SilentlyContinue
        Write-Host "Packing gzip tarball..."
        & $tarPath -czf $tarballPath -C $stageDir .
        if ($LASTEXITCODE -ne 0) { throw "tar pack failed (exit $LASTEXITCODE)." }

        $remoteTgz = "/tmp/flora-deploy-$ts.tgz"
        $scpExe = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @($tarballPath, "${User}@${Server}:${remoteTgz}")
        Write-Host "Uploading tarball (scp)..."
        & scp @scpExe
        if ($LASTEXITCODE -ne 0) { throw "scp failed (exit $LASTEXITCODE)." }

        $remoteExtract = "set -euo pipefail; export DEBIAN_FRONTEND=noninteractive; yes N | dpkg --configure -a 2>/dev/null || true; export TS=$ts; mkdir -p /tmp/flora-d-$ts; tar -xzf $remoteTgz -C /tmp/flora-d-$ts; bash /tmp/flora-d-$ts/remote_deploy_payload_install.sh; rm -f $remoteTgz"
        Write-Host "Extracting and installing (ssh)..."
        & ssh @sshExe $remoteExtract
        $deployExit = $LASTEXITCODE
    } else {
        & $tarPath -czf - -C $stageDir . | & ssh @sshExe $remoteCmd
        $deployExit = $LASTEXITCODE
    }
    if ($deployExit -ne 0) { throw "ssh deploy failed (exit $deployExit)." }

    Write-Host "Done."
    Write-Host "  Next: curl -sI http://127.0.0.1:3000/ ; curl -s http://127.0.0.1:5290/health"
    Write-Host ('  Open https://' + $PublicSubdomain + '.' + $Domain + '/login?b=' + $webBuildId)
    Write-Host ('  Apex shell: https://' + $Domain + '/health')
    Write-Host '  CDN: cache /_next/static/ only; bypass HTML and /api/* — then purge is rarely needed.'
    if (-not [string]::IsNullOrWhiteSpace($resolvedPublic)) {
        Write-Host '  Post-media fix: if images still fail after deploy, purge CDN for /api/auth/posts/images/* (build embeds cross-origin API URLs).'
    }
    Write-Host '  After nginx bootstrap changes: re-run remote-bootstrap on VPS or redeploy so post-media GET bypasses Next.'
}
finally {
    if ($deployOnWindows -and (Test-Path -LiteralPath $tarballPath)) {
        Remove-Item -LiteralPath $tarballPath -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $stageDir) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
