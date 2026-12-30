# Deploy Rust flora-api to VPS (Phase 5: sole HTTP host on :5290, no .NET).
# Usage:
#   .\scripts\deploy_flora_api.ps1
#   .\scripts\deploy_flora_api.ps1 -SkipBuild
#   .\scripts\deploy_flora_api.ps1 -BuildMode Wsl
#   .\scripts\deploy_flora_api.ps1 -BuildMode Remote
#   .\scripts\deploy_flora_api.ps1 -BinaryPath path\to\flora-api
#
# BuildMode Auto: Linux host -> Local; Windows + WSL (bash+cargo) -> Wsl; else Remote.
param(
    [string] $Server = "",
    [string] $User = "root",
    [string] $IdentityFile = "",
    [string] $RemotePath = "/opt/flora-ecosystem/runtime/gateway",
    [ValidateSet("Auto", "Wsl", "Remote", "Local", "Binary")]
    [string] $BuildMode = "Auto",
    [string] $BinaryPath = "",
    [string] $MigratorBinaryPath = "",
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

function ConvertTo-WslPath {
    param([string] $WinPath)
    $full = (Resolve-Path -LiteralPath $WinPath).Path
    if ($full -match '^([A-Za-z]):\\(.*)$') {
        $drive = $Matches[1].ToLowerInvariant()
        $rest = $Matches[2] -replace '\\', '/'
        return "/mnt/$drive/$rest"
    }
    throw "Cannot convert path to WSL: $WinPath"
}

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
    }
    $text = [System.Text.Encoding]::UTF8.GetString($bytes, $offset, $bytes.Length - $offset)
    $text = $text -replace "`r`n", "`n" -replace "`r", "`n"
    [System.IO.File]::WriteAllText($StagingPath, $text, [System.Text.UTF8Encoding]::new($false))
}

function Join-UnixLines {
    param([Parameter(Mandatory = $true)][string[]] $Lines)
    return (($Lines | ForEach-Object { $_ }) -join "`n") + "`n"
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

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot
& node (Join-Path $RepoRoot "scripts\sync_version.mjs")

$onWindowsHost = $env:OS -eq "Windows_NT"
$onLinuxHost = -not $onWindowsHost -and ($PSVersionTable.Platform -eq "Unix")
# WSL relay may exist without a distro/bash (Docker Desktop stub) - require bash + cargo.
$wslOk = $false
if ($onWindowsHost) {
    try {
        $null = & wsl -e bash -lc "command -v cargo >/dev/null" 2>$null
        $wslOk = ($LASTEXITCODE -eq 0)
    } catch {
        $wslOk = $false
    }
}

if ($BuildMode -eq "Auto") {
    if (-not [string]::IsNullOrWhiteSpace($BinaryPath) -or $SkipBuild) {
        $BuildMode = "Binary"
    } elseif ($onLinuxHost) {
        $BuildMode = "Local"
    } elseif ($wslOk) {
        $BuildMode = "Wsl"
    } else {
        $BuildMode = "Remote"
        if ($onWindowsHost) {
            Write-Host "WSL bash/cargo unavailable - using remote cargo build on VPS."
        }
    }
}

Write-Host "BuildMode=$BuildMode"

$releaseBinCandidates = @(
    (Join-Path $RepoRoot "target\release\flora-api"),
    (Join-Path $RepoRoot "target\x86_64-unknown-linux-gnu\release\flora-api")
)
$releaseMigratorCandidates = @(
    (Join-Path $RepoRoot "target\release\flora-migrate"),
    (Join-Path $RepoRoot "target\x86_64-unknown-linux-gnu\release\flora-migrate")
)

$builtBinary = $null
$builtMigrator = $null
if ($BuildMode -eq "Binary" -or $SkipBuild) {
    if (-not [string]::IsNullOrWhiteSpace($BinaryPath)) {
        $builtBinary = (Resolve-Path -LiteralPath $BinaryPath).Path
    } else {
        foreach ($c in $releaseBinCandidates) {
            if (Test-Path -LiteralPath $c) {
                $builtBinary = $c
                break
            }
        }
    }
    if (-not $builtBinary) {
        throw "No Linux flora-api binary. Build first or pass -BinaryPath / use -BuildMode Wsl|Remote|Local."
    }
    if (-not [string]::IsNullOrWhiteSpace($MigratorBinaryPath)) {
        $builtMigrator = (Resolve-Path -LiteralPath $MigratorBinaryPath).Path
    } elseif (-not [string]::IsNullOrWhiteSpace($BinaryPath)) {
        $siblingMigrator = Join-Path (Split-Path -Parent $builtBinary) "flora-migrate"
        if (Test-Path -LiteralPath $siblingMigrator) {
            $builtMigrator = $siblingMigrator
        }
    } else {
        foreach ($c in $releaseMigratorCandidates) {
            if (Test-Path -LiteralPath $c) {
                $builtMigrator = $c
                break
            }
        }
    }
    if (-not $builtMigrator) {
        throw "No Linux flora-migrate binary. Build first or pass -MigratorBinaryPath / use -BuildMode Wsl|Remote|Local."
    }
    Write-Host "Using binaries: $builtBinary; $builtMigrator"
} elseif ($BuildMode -eq "Local") {
    Write-Host "cargo build -p flora-api -p flora-migrate --release --features fcs2 ..."
    cargo build -p flora-api -p flora-migrate --release --features fcs2
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)." }
    $builtBinary = Join-Path $RepoRoot "target\release\flora-api"
    $builtMigrator = Join-Path $RepoRoot "target\release\flora-migrate"
    if (-not (Test-Path -LiteralPath $builtBinary) -or -not (Test-Path -LiteralPath $builtMigrator)) {
        throw "Missing flora-api or flora-migrate after local build."
    }
} elseif ($BuildMode -eq "Wsl") {
    if (-not $wslOk) {
        throw "WSL bash/cargo unavailable. Use -BuildMode Remote or install a WSL distro with Rust."
    }
    $wslRoot = ConvertTo-WslPath $RepoRoot
    Write-Host "WSL cargo build -p flora-api -p flora-migrate --release --features fcs2 (cwd $wslRoot) ..."
    & wsl -e bash -lc "set -euo pipefail; cd '$wslRoot'; cargo build -p flora-api -p flora-migrate --release --features fcs2"
    if ($LASTEXITCODE -ne 0) { throw "WSL cargo build failed (exit $LASTEXITCODE)." }
    $builtBinary = Join-Path $RepoRoot "target\release\flora-api"
    $builtMigrator = Join-Path $RepoRoot "target\release\flora-migrate"
    if (-not (Test-Path -LiteralPath $builtBinary) -or -not (Test-Path -LiteralPath $builtMigrator)) {
        throw "Missing flora-api or flora-migrate after WSL build."
    }
}

$ts = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
$stageDir = Join-Path $env:TEMP "flora-api-deploy-stage-$ts"
$tarballPath = Join-Path $env:TEMP "flora-api-deploy-$ts.tgz"
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

try {
    $installSrc = Join-Path $PSScriptRoot "remote_install_flora_api.sh"
    Expand-ToUnixLfFile -SourcePath $installSrc -StagingPath (Join-Path $stageDir "remote_install_flora_api.sh")

    $versionsSrc = Join-Path $RepoRoot "backend\flora_versions.json"
    if (-not (Test-Path -LiteralPath $versionsSrc)) {
        $versionsSrc = Join-Path $RepoRoot "flora_versions.json"
    }
    Copy-Item -LiteralPath $versionsSrc -Destination (Join-Path $stageDir "flora_versions.json") -Force

    $appsettingsSrc = Join-Path $RepoRoot "backend\appsettings.json"
    if (Test-Path -LiteralPath $appsettingsSrc) {
        Copy-Item -LiteralPath $appsettingsSrc -Destination (Join-Path $stageDir "appsettings.json") -Force
    }

    $sshExe = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @("${User}@${Server}")
    # Several tar.exe may be in PATH (Git for Windows + System32); prefer Windows bsdtar,
    # because GNU tar reads the "C:" drive prefix as a remote host.
    $tarCandidates = @(Get-Command -Name tar -CommandType Application -ErrorAction Stop)
    $systemTar = $tarCandidates |
        Where-Object { $_.Path -like (Join-Path $env:SystemRoot "System32\tar.exe") } |
        Select-Object -First 1
    $tarPath = if ($systemTar) { $systemTar.Path } else { $tarCandidates[0].Path }

    if ($BuildMode -eq "Remote") {
        Write-Host "Packing source for remote cargo build..."
        $srcTar = Join-Path $env:TEMP "flora-api-src-$ts.tgz"
        $excludeFile = Join-Path $env:TEMP "flora-api-tar-exclude-$ts.txt"
        @(
            "target"
            "target"
            "node_modules"
            "apps/web/.next"
            "apps/mobile/android"
            "apps/mobile/ios"
            ".git"
            "*.apk"
        ) | Set-Content -LiteralPath $excludeFile -Encoding ascii

        Push-Location $RepoRoot
        try {
            # .cargo/config.toml sets target-dir=target; include it so remote matches.
            & $tarPath -czf $srcTar --exclude-from=$excludeFile `
                Cargo.toml Cargo.lock rust-toolchain.toml .cargo `
                backend products packages tools scripts infrastructure `
                version flora_versions.json 2>$null
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $srcTar)) {
                throw "source tar failed."
            }
        } finally {
            Pop-Location
        }

        $remoteSrcTgz = "/tmp/flora-api-src-$ts.tgz"
        Write-Host "Uploading sources (scp)..."
        $scpSrc = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @($srcTar, "${User}@${Server}:${remoteSrcTgz}")
        & scp @scpSrc
        if ($LASTEXITCODE -ne 0) { throw "scp sources failed (exit $LASTEXITCODE)." }

        # Write remote build script to a file and run via bash — avoids ssh -c quote/paren breakage.
        $remoteBuildShLocal = Join-Path $env:TEMP "flora-api-remote-build-$ts.sh"
        $remoteBuildShRemote = "/tmp/flora-api-remote-build-$ts.sh"
        $remoteBuildBody = @"
set -euo pipefail
shopt -s nullglob
export DEBIAN_FRONTEND=noninteractive
BUILD_ROOT=/opt/flora-ecosystem/build
SRC="`$BUILD_ROOT/src"
OUT=/tmp/flora-api-bin-$ts
MIGRATE_OUT=/tmp/flora-migrate-bin-$ts
REMOTE_SRC_TGZ=$remoteSrcTgz
mkdir -p "`$SRC"
# Keep cargo incremental cache; never reuse a previous release binary (would skip new code).
if [ ! -d "`$SRC/target" ] && [ ! -d "`$SRC/Target" ]; then
  for old in /tmp/flora-api-src-*/Target /tmp/flora-api-src-*/target; do
    if [ -d "`$old" ]; then
      echo "Adopting cargo cache from `$old"
      base=`$(basename "`$old")
      mv "`$old" "`$SRC/`$base"
      break
    fi
  done
fi
if [ -d "`$SRC/target" ] && [ ! -e "`$SRC/Target" ]; then
  mv "`$SRC/target" "`$SRC/Target"
fi
# Drop stale release binaries so we cannot accidentally ship old hosts/tools.
rm -f /tmp/flora-api-src-*/target/release/flora-api /tmp/flora-api-src-*/target/release/flora-api \
  /tmp/flora-api-src-*/target/release/flora-migrate /tmp/flora-api-src-*/target/release/flora-migrate 2>/dev/null || true
tar -xzf "`$REMOTE_SRC_TGZ" -C "`$SRC"
rm -f "`$REMOTE_SRC_TGZ"
if [ -f "`$HOME/.cargo/env" ]; then
  . "`$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "Installing rustup on VPS first run..."
  curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain 1.97.0 --profile minimal
  . "`$HOME/.cargo/env"
fi
if ! command -v cc >/dev/null 2>&1 && command -v apt-get >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq build-essential pkg-config libssl-dev protobuf-compiler
fi
if ! command -v protoc >/dev/null 2>&1 && command -v apt-get >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq protobuf-compiler
fi
cd "`$SRC"
cargo build -p flora-api -p flora-migrate --release --features fcs2
BIN=
for cand in target/release/flora-api target/release/flora-api; do
  if [ -x "`$cand" ]; then
    BIN=`$cand
    break
  fi
done
if [ -z "`$BIN" ]; then
  echo "flora-api binary not found under target/ or target/"
  ls -la target/release target/release 2>/dev/null || true
  exit 1
fi
install -m 755 "`$BIN" "`$OUT"
echo "Built `$BIN -> `$OUT"
MIGRATE_BIN=
for cand in target/release/flora-migrate target/release/flora-migrate; do
  if [ -x "`$cand" ]; then
    MIGRATE_BIN=`$cand
    break
  fi
done
if [ -z "`$MIGRATE_BIN" ]; then
  echo "flora-migrate binary not found under target/ or target/"
  exit 1
fi
install -m 755 "`$MIGRATE_BIN" "`$MIGRATE_OUT"
echo "Built `$MIGRATE_BIN -> `$MIGRATE_OUT"
"@
        $remoteBuildBody = $remoteBuildBody -replace "`r`n", "`n" -replace "`r", "`n"
        [System.IO.File]::WriteAllText($remoteBuildShLocal, $remoteBuildBody, [System.Text.UTF8Encoding]::new($false))

        $scpBuildSh = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @($remoteBuildShLocal, "${User}@${Server}:${remoteBuildShRemote}")
        & scp @scpBuildSh
        if ($LASTEXITCODE -ne 0) { throw "scp remote-build script failed (exit $LASTEXITCODE)." }

        Write-Host "Building on VPS (salvages last /tmp binary if present; else persistent incremental cargo)..."
        & ssh @sshExe "bash $remoteBuildShRemote"
        $buildEc = $LASTEXITCODE
        & ssh @sshExe "rm -f $remoteBuildShRemote" 2>$null
        Remove-Item -LiteralPath $remoteBuildShLocal -Force -ErrorAction SilentlyContinue
        if ($buildEc -ne 0) { throw "remote cargo build failed (exit $buildEc)." }

        $remoteBin = "/tmp/flora-api-bin-$ts"
        $remoteMigrator = "/tmp/flora-migrate-bin-$ts"
        $localBin = Join-Path $stageDir "flora-api"
        $localMigrator = Join-Path $stageDir "flora-migrate"
        Write-Host "Downloading built binaries..."
        $scpDown = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @("${User}@${Server}:${remoteBin}", $localBin)
        & scp @scpDown
        if ($LASTEXITCODE -ne 0) { throw "scp flora-api download failed (exit $LASTEXITCODE)." }
        $scpMigratorDown = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @("${User}@${Server}:${remoteMigrator}", $localMigrator)
        & scp @scpMigratorDown
        if ($LASTEXITCODE -ne 0) { throw "scp flora-migrate download failed (exit $LASTEXITCODE)." }
        & ssh @sshExe "rm -f $remoteBin $remoteMigrator"
    } else {
        Copy-Item -LiteralPath $builtBinary -Destination (Join-Path $stageDir "flora-api") -Force
        Copy-Item -LiteralPath $builtMigrator -Destination (Join-Path $stageDir "flora-migrate") -Force
    }

    if (
        -not (Test-Path -LiteralPath (Join-Path $stageDir "flora-api")) -or
        -not (Test-Path -LiteralPath (Join-Path $stageDir "flora-migrate"))
    ) {
        throw "Staging payload missing flora-api or flora-migrate binary."
    }

    Remove-Item -LiteralPath $tarballPath -Force -ErrorAction SilentlyContinue
    Write-Host "Packing install payload..."
    & $tarPath -czf $tarballPath -C $stageDir .
    if ($LASTEXITCODE -ne 0) { throw "tar pack failed (exit $LASTEXITCODE)." }

    $remoteTgz = "/tmp/flora-api-deploy-$ts.tgz"
    Write-Host "Uploading payload (scp)..."
    $scpPayload = @(New-SshTransportOpts -IdentityKey $IdentityFile) + @($tarballPath, "${User}@${Server}:${remoteTgz}")
    & scp @scpPayload
    if ($LASTEXITCODE -ne 0) { throw "scp payload failed (exit $LASTEXITCODE)." }

    $remoteInstall = Join-UnixLines @(
        "set -euo pipefail"
        "export DEBIAN_FRONTEND=noninteractive"
        "yes N | dpkg --configure -a 2>/dev/null || true"
        "mkdir -p /tmp/flora-api-d-$ts"
        "tar -xzf $remoteTgz -C /tmp/flora-api-d-$ts"
        "bash /tmp/flora-api-d-$ts/remote_install_flora_api.sh /tmp/flora-api-d-$ts"
        "rm -rf /tmp/flora-api-d-$ts $remoteTgz"
    )
    Write-Host "Installing Flora API on VPS..."
    & ssh @sshExe $remoteInstall
    if ($LASTEXITCODE -ne 0) { throw "ssh install failed (exit $LASTEXITCODE)." }

    Write-Host "Done."
    Write-Host "  Remote path: $RemotePath"
    Write-Host "  Health: curl -s http://127.0.0.1:5290/health"
    Write-Host "  Version: curl -s http://127.0.0.1:5290/version"
} finally {
    Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $tarballPath -Force -ErrorAction SilentlyContinue
}
