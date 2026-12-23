#Requires -Version 5.1
<#
  Shared Android SDK/JDK + adb helpers for Flora Mobile scripts.
  Dot-source: . (Join-Path $PSScriptRoot "mobile_android_env.ps1")
#>
Set-StrictMode -Version Latest

# Held by Enter-FloraAndroidWorkspaceLock; dot-sourced into the caller scope.
$script:FloraAndroidWorkspaceLock = $null

function Test-AndroidSdkPath([string]$path) {
    if ([string]::IsNullOrWhiteSpace($path)) { return $false }
    if ($path.Length -lt 4) { return $false }
    return Test-Path (Join-Path $path "platform-tools")
}

function Resolve-AndroidSdk {
    $raw = @(
        $env:ANDROID_HOME,
        $env:ANDROID_SDK_ROOT,
        (Join-Path $env:LOCALAPPDATA "Android\Sdk"),
        "$env:USERPROFILE\AppData\local\Android\Sdk"
    ) | Where-Object { Test-AndroidSdkPath $_ } | Select-Object -Unique
    $candidates = @($raw)
    if ($candidates.Count -eq 0) {
        throw @"
Android SDK not found.
Install Android Studio, open SDK Manager, then set:
  `$env:ANDROID_HOME = `"$env:LOCALAPPDATA\Android\Sdk`"
"@
    }
    return $candidates[0]
}

function Resolve-AndroidJdk {
    $studioJbr = @(
        "$env:ProgramFiles\Android\Android Studio\jbr",
        "${env:ProgramFiles(x86)}\Android\Android Studio\jbr"
    ) | Where-Object { $_ -and (Test-Path (Join-Path $_ "bin\java.exe")) } | Select-Object -First 1
    if ($studioJbr) { return $studioJbr }
    if ($env:JAVA_HOME -and (Test-Path (Join-Path $env:JAVA_HOME "bin\java.exe"))) {
        return $env:JAVA_HOME
    }
    throw "JDK not found. Install Android Studio (includes JBR 21)."
}

function Write-LocalPropertiesSdk([string]$sdkPath, [string]$filePath) {
    $gradleSdk = ($sdkPath -replace '\\', '/').Trim()
    $line = 'sdk.dir=' + $gradleSdk
    [System.IO.File]::WriteAllText($filePath, $line + [Environment]::NewLine, [System.Text.Encoding]::ASCII)
}

function Initialize-FloraAndroidBuildEnv {
    param(
        [string] $MobileDir,
        [string] $RepoRoot
    )

    $sdk = Resolve-AndroidSdk
    $jdk = Resolve-AndroidJdk
    $localProps = Join-Path $MobileDir "android\local.properties"
    if (Test-Path (Split-Path $localProps -Parent)) {
        Write-LocalPropertiesSdk $sdk $localProps
    }

    $env:ANDROID_HOME = $sdk
    $env:ANDROID_SDK_ROOT = $sdk
    $env:JAVA_HOME = $jdk
    $env:Path = "$jdk\bin;" + $env:Path
    $env:CI = "1"

    Write-Host "ANDROID_HOME=$sdk"
    Write-Host "JAVA_HOME=$jdk"
    if (Test-Path $localProps) {
        Write-Host "local.properties -> $localProps"
    }

    return @{ Sdk = $sdk; Jdk = $jdk }
}

function Invoke-Adb {
    param(
        [Parameter(ValueFromRemainingArguments = $true)]
        [string[]] $ArgumentList
    )

    # adb writes informational lines (e.g. daemon startup) to stderr; with
    # $ErrorActionPreference = Stop that becomes a terminating NativeCommandError.
    $prevErrorAction = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $raw = & adb @ArgumentList 2>&1
        $exitCode = $LASTEXITCODE
        $lines = @(
            foreach ($item in @($raw)) {
                if ($item -is [System.Management.Automation.ErrorRecord]) {
                    [string]$item.ToString()
                } else {
                    [string]$item
                }
            }
        )
        return [PSCustomObject]@{
            Output   = $lines
            ExitCode = $exitCode
        }
    }
    finally {
        $ErrorActionPreference = $prevErrorAction
    }
}

function Ensure-AdbReady {
    Invoke-Adb start-server | Out-Null
}

function Get-AdbDeviceSerial {
    $result = Invoke-Adb devices
    if ($result.ExitCode -ne 0) {
        throw "adb devices failed with exit code $($result.ExitCode)."
    }
    $lines = @($result.Output | Select-Object -Skip 1 | Where-Object { $_.Trim() -ne "" })
    $authorized = @($lines | Where-Object { $_ -match "\tdevice$" })
    if ($authorized.Count -eq 0) {
        throw "No authorized Android device. Connect USB debugging and run 'Flora Social Android: debug (USB)'."
    }
    if ($authorized.Count -gt 1) {
        Write-Warning "Multiple devices; using first: $($authorized[0])"
    }
    return ($authorized[0] -split "`t")[0]
}

$script:FloraAndroidPackageProduction = "social.flora.mobile"
$script:FloraAndroidPackageDevelopment = "social.flora.mobile.dev"

function Get-FloraAndroidPackageId {
    param(
        [ValidateSet("development", "production")]
        [string] $Variant = "production"
    )
    if ($Variant -eq "development") { return $script:FloraAndroidPackageDevelopment }
    return $script:FloraAndroidPackageProduction
}

function Test-FloraPackageInstalled {
    param(
        [ValidateSet("development", "production")]
        [string] $Variant = "production"
    )
    $packageId = Get-FloraAndroidPackageId $Variant
    $result = Invoke-Adb shell pm path $packageId
    $path = $result.Output -join "`n"
    return ($result.ExitCode -eq 0) -and ($path -match "package:")
}

function Test-FloraDevClientInstalled {
    if (-not (Test-FloraPackageInstalled -Variant development)) { return $false }
    $packageId = Get-FloraAndroidPackageId development
    $result = Invoke-Adb shell dumpsys package $packageId
    if ($result.ExitCode -ne 0) { return $false }
    $dump = $result.Output -join "`n"
    return ($dump -match "expo\.modules\.devlauncher|expo\.modules\.devmenu")
}

function Ensure-MobileEnvFile([string]$mobileDir) {
    $envFile = Join-Path $mobileDir ".env"
    $envExample = Join-Path $mobileDir ".env.example"
    if (-not (Test-Path $envFile) -and (Test-Path $envExample)) {
        Copy-Item $envExample $envFile
        Write-Host "Created apps/mobile/.env from .env.example"
    }
    if (-not (Test-Path $envFile)) {
        throw "Missing apps/mobile/.env (copy from .env.example and set EXPO_PUBLIC_API_URL)."
    }
}

function Ensure-FfmpegAndroid([string]$repoRoot, [string]$mobileDir) {
    Push-Location $repoRoot
    try {
        Write-Host "patch ffmpeg-kit-react-native ..."
        node (Join-Path $repoRoot "scripts\patch_ffmpeg_kit.mjs")
        if ($LASTEXITCODE -ne 0) { throw "patch_ffmpeg_kit.mjs failed" }
        Write-Host "ensure ffmpeg-kit AAR ..."
        node (Join-Path $repoRoot "scripts\ensure_ffmpeg_android_aar.mjs")
        if ($LASTEXITCODE -ne 0) { throw "ensure_ffmpeg_android_aar.mjs failed" }
    }
    finally {
        Pop-Location
    }
}

function Test-FrcIAndroidNativePresent([string]$repoRoot) {
    $so = Join-Path $repoRoot "apps\mobile\modules\flora_frc_i\android\src\main\jniLibs\arm64-v8a\libfrc_i_mobile_ffi.so"
    if (-not (Test-Path $so)) { return $false }
    $soTime = (Get-Item $so).LastWriteTimeUtc
    $inputs = @(
        (Join-Path $repoRoot "Cargo.lock"),
        (Join-Path $repoRoot "products\frc\crates\frc_i"),
        (Join-Path $repoRoot "products\frc\crates\frc_i_integration"),
        (Join-Path $repoRoot "products\frc\crates\frc_i_mobile_ffi")
    )
    foreach ($input in $inputs) {
        if ((Test-Path $input -PathType Leaf) -and (Get-Item $input).LastWriteTimeUtc -gt $soTime) {
            return $false
        }
        if (Test-Path $input -PathType Container) {
            $newer = Get-ChildItem $input -Recurse -File |
                Where-Object { $_.Extension -eq ".rs" -or $_.Name -eq "Cargo.toml" } |
                Where-Object { $_.LastWriteTimeUtc -gt $soTime } |
                Select-Object -First 1
            if ($newer) { return $false }
        }
    }
    return $true
}

function Ensure-FrcIAndroidNative([string]$repoRoot) {
    if (Test-FrcIAndroidNativePresent $repoRoot) {
        Write-Host "FRC-I native (libfrc_i_mobile_ffi.so) present."
        return
    }

    Write-Host "Building FRC-I native Android libs (cargo-ndk / frc-i-mobile-ffi) ..."
    & (Join-Path $repoRoot "scripts\build_frc_i_mobile_android.ps1")
    if ($LASTEXITCODE -ne 0) {
        throw "build_frc_i_mobile_android.ps1 failed (need cargo-ndk + Android NDK)."
    }
    $so = Join-Path $repoRoot "apps\mobile\modules\flora_frc_i\android\src\main\jniLibs\arm64-v8a\libfrc_i_mobile_ffi.so"
    if (-not (Test-Path $so)) {
        throw "FRC-I native build finished but libfrc_i_mobile_ffi.so is still missing."
    }
}

function Test-FscpSecurePushAndroidNativePresent([string]$repoRoot) {
    $so = Join-Path $repoRoot "apps\mobile\modules\flora_secure_push\android\src\main\jniLibs\arm64-v8a\libfscp_mobile_ffi.so"
    if (-not (Test-Path $so)) { return $false }
    $soTime = (Get-Item $so).LastWriteTimeUtc
    $inputs = @(
        (Join-Path $repoRoot "Cargo.lock"),
        (Join-Path $repoRoot "products\fscp\crates\fscp_core"),
        (Join-Path $repoRoot "products\fscp\crates\fscp_crypto"),
        (Join-Path $repoRoot "products\fscp\crates\fscp_mobile_ffi")
    )
    foreach ($input in $inputs) {
        if ((Test-Path $input -PathType Leaf) -and (Get-Item $input).LastWriteTimeUtc -gt $soTime) {
            return $false
        }
        if (Test-Path $input -PathType Container) {
            $newer = Get-ChildItem $input -Recurse -File |
                Where-Object { $_.Extension -eq ".rs" -or $_.Name -eq "Cargo.toml" } |
                Where-Object { $_.LastWriteTimeUtc -gt $soTime } |
                Select-Object -First 1
            if ($newer) { return $false }
        }
    }
    return $true
}

function Ensure-FscpSecurePushAndroidNative([string]$repoRoot) {
    if (Test-FscpSecurePushAndroidNativePresent $repoRoot) {
        Write-Host "FSCP secure-push native (libfscp_mobile_ffi.so) present."
        return
    }
    Write-Host "Building FSCP secure-push Android libs ..."
    & (Join-Path $repoRoot "scripts\build_fscp_mobile_android.ps1")
    if ($LASTEXITCODE -ne 0) {
        throw "build_fscp_mobile_android.ps1 failed."
    }
    # Post-build: existence only (same as FRC-I). Freshness gated the rebuild;
    # build_fscp_mobile_android.ps1 stamps jniLibs mtimes after cargo-ndk copy.
    $so = Join-Path $repoRoot "apps\mobile\modules\flora_secure_push\android\src\main\jniLibs\arm64-v8a\libfscp_mobile_ffi.so"
    if (-not (Test-Path $so)) {
        throw "FSCP secure-push native build finished but libfscp_mobile_ffi.so is still missing."
    }
}

function Test-FloraClientFfiAndroidNativePresent([string]$repoRoot) {
    $so = Join-Path $repoRoot "apps\mobile\modules\flora_client_ffi\android\src\main\jniLibs\arm64-v8a\libflora_client_ffi.so"
    if (-not (Test-Path $so)) { return $false }
    $soTime = (Get-Item $so).LastWriteTimeUtc
    $inputs = @(
        (Join-Path $repoRoot "Cargo.lock"),
        (Join-Path $repoRoot "products\flora_client\crates\flora_client_native"),
        (Join-Path $repoRoot "products\flora_client\crates\flora_client_ffi")
    )
    foreach ($input in $inputs) {
        if ((Test-Path $input -PathType Leaf) -and (Get-Item $input).LastWriteTimeUtc -gt $soTime) {
            return $false
        }
        if (Test-Path $input -PathType Container) {
            $newer = Get-ChildItem $input -Recurse -File |
                Where-Object { $_.Extension -eq ".rs" -or $_.Name -eq "Cargo.toml" } |
                Where-Object { $_.LastWriteTimeUtc -gt $soTime } |
                Select-Object -First 1
            if ($newer) { return $false }
        }
    }
    return $true
}

function Ensure-FloraClientFfiAndroidNative([string]$repoRoot) {
    if (Test-FloraClientFfiAndroidNativePresent $repoRoot) {
        Write-Host "Flora client FFI native (libflora_client_ffi.so) present."
        return
    }
    Write-Host "Building flora-client-ffi Android libs (cargo-ndk, fcs2) ..."
    & (Join-Path $repoRoot "apps\mobile\scripts\build_flora_client_ffi_android.ps1")
    if ($LASTEXITCODE -ne 0) {
        throw "build_flora_client_ffi_android.ps1 failed (need cargo-ndk + Android NDK)."
    }
    $so = Join-Path $repoRoot "apps\mobile\modules\flora_client_ffi\android\src\main\jniLibs\arm64-v8a\libflora_client_ffi.so"
    if (-not (Test-Path $so)) {
        throw "Flora client FFI native build finished but libflora_client_ffi.so is still missing."
    }
}

function Get-FreeSubstDrive {
    foreach ($letter in @('Z', 'Y', 'X', 'W', 'V', 'U', 'T', 'S', 'R', 'Q', 'P', 'O', 'N', 'M', 'L', 'K', 'J', 'I', 'H', 'G', 'F', 'E', 'D')) {
        $drive = "${letter}:"
        if (-not (Test-Path $drive)) { return $drive }
    }
    return $null
}

function Invoke-FromShortRoot([string]$longRoot, [scriptblock]$Action) {
    $drive = Get-FreeSubstDrive
    if (-not $drive) {
        Write-Warning "No free drive letter for subst; building from long path (may hit MAX_PATH on Windows)."
        Push-Location $longRoot
        try { & $Action } finally { Pop-Location }
        return
    }

    $mapped = $false
    try {
        subst $drive $longRoot | Out-Null
        $mapped = $true
        $shortRoot = Join-Path $drive "\"
        Write-Host "Using subst $drive -> $longRoot"
        Push-Location $shortRoot
        & $Action
    }
    finally {
        Pop-Location
        if ($mapped) { subst $drive /d | Out-Null }
    }
}

function Enter-FloraAndroidWorkspaceLock {
    param([string]$MobileDir)

    if ($script:FloraAndroidWorkspaceLock) { return }

    $lockDir = Join-Path $env:LOCALAPPDATA "Flora"
    New-Item -ItemType Directory -Path $lockDir -Force | Out-Null
    $lockPath = Join-Path $lockDir "android-workspace.lock"

    try {
        $stream = [System.IO.File]::Open(
            $lockPath,
            [System.IO.FileMode]::OpenOrCreate,
            [System.IO.FileAccess]::ReadWrite,
            [System.IO.FileShare]::None
        )
    }
    catch {
        throw @"
Another Flora Android build is already using $MobileDir\android.
Wait for it to finish (or stop it), then retry.
Lock file: $lockPath
$($_.Exception.Message)
"@
    }

    $script:FloraAndroidWorkspaceLock = $stream
}

function Exit-FloraAndroidWorkspaceLock {
    if (-not $script:FloraAndroidWorkspaceLock) { return }
    $stream = $script:FloraAndroidWorkspaceLock
    $script:FloraAndroidWorkspaceLock = $null
    $stream.Dispose()
}

function Assert-FloraAndroidReleaseProject([string]$AndroidDir) {
    $gradle = Join-Path $AndroidDir "app\build.gradle"
    if (-not (Test-Path -LiteralPath $gradle)) {
        throw "Missing $gradle. Re-run the release so android_gen is synced into android/."
    }

    $content = Get-Content -LiteralPath $gradle -Raw
    if ($content -match "social\.flora\.mobile\.dev") {
        throw @"
apps/mobile/android is a Flora Dev project (social.flora.mobile.dev).
A dev prebuild replaced the release project during the build. Re-run the release APK task.
"@
    }
    if ($content -notmatch "social\.flora\.mobile") {
        throw "apps/mobile/android is not the Flora release project (expected social.flora.mobile)."
    }
    if (-not (Test-Path -LiteralPath (Join-Path $AndroidDir ".flora-build-mode"))) {
        throw "apps/mobile/android has no .flora-build-mode marker; it was not produced by the release prebuild. Re-run the release APK task."
    }
}

function Stop-AndroidGradleDaemons {
    param([string]$MobileDir)
    $androidDir = Join-Path $MobileDir "android"
    $gradlew = Join-Path $androidDir "gradlew.bat"
    if (-not (Test-Path $gradlew)) { return }
    Write-Host "Stopping Gradle daemons (unlock android/) ..."
    Push-Location $androidDir
    try {
        & .\gradlew.bat --stop 2>$null | Out-Null
    }
    finally {
        Pop-Location
    }
    Start-Sleep -Seconds 2
}

function Remove-LockedDirectory {
    param([string]$Path)
    if (-not (Test-Path $Path)) { return }
    for ($i = 0; $i -lt 8; $i++) {
        try {
            Remove-Item -LiteralPath $Path -Recurse -Force -ErrorAction Stop
            return
        }
        catch {
            if ($i -ge 7) {
                throw @"
Cannot remove locked folder: $Path
Close Android Studio, Gradle builds, and file explorers on apps/mobile/android, then retry.
$($_.Exception.Message)
"@
            }
            Write-Host "Retry remove $Path ($($i + 1)/8) ..."
            Start-Sleep -Seconds 2
        }
    }
}

function Sync-AndroidFromStaging {
    param(
        [string]$SourceAndroidDir,
        [string]$TargetAndroidDir
    )
    New-Item -ItemType Directory -Path $TargetAndroidDir -Force | Out-Null
    Write-Host "Sync $SourceAndroidDir -> $TargetAndroidDir ..."
    & robocopy $SourceAndroidDir $TargetAndroidDir /MIR /E /NFL /NDL /NJH /NJS /nc /ns /np | Out-Null
    $robocopyExit = $LASTEXITCODE
    if ($robocopyExit -ge 8) {
        throw "robocopy android sync failed with exit code $robocopyExit"
    }
}

function Assert-FloraAndroidDevPackage([string]$AndroidDir) {
    $gradle = Join-Path $AndroidDir "app\build.gradle"
    if (-not (Test-Path $gradle)) {
        throw "Missing $gradle after prebuild."
    }
    $content = Get-Content $gradle -Raw
    if ($content -notmatch "social\.flora\.mobile\.dev") {
        throw "android/ is not Flora Dev (expected applicationId social.flora.mobile.dev). Set APP_VARIANT=development."
    }
}

function Invoke-ExpoAndroidPrebuildClean {
    param([string]$MobileDir)
    $androidDir = Join-Path $MobileDir "android"
    $stage = Join-Path $MobileDir (".prebuild-stage-dev-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
    $skipNames = @(
        "android", "android_gen", "node_modules", ".expo", "dist",
        ".prebuild-stage", ".prebuild-stage-dev", ".git", ".kotlin"
    )

    Stop-AndroidGradleDaemons $MobileDir

    Remove-LockedDirectory $stage
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Get-ChildItem $MobileDir -Force |
        Where-Object {
            $skipNames -notcontains $_.Name -and
            $_.Name -notlike ".prebuild-stage*" -and
            $_.Name -notlike ".prebuild-stage-dev*"
        } |
        ForEach-Object {
            Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $stage $_.Name) -Recurse -Force
        }

    $nmLink = Join-Path $stage "node_modules"
    if (-not (Test-Path $nmLink)) {
        cmd /c mklink /J "$nmLink" (Join-Path $MobileDir "node_modules") | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Failed to junction node_modules into prebuild stage." }
    }

    Write-Host "expo prebuild in staging folder (avoids locked apps/mobile/android) ..."
    Push-Location $stage
    try {
        npx expo prebuild --platform android --no-install
        if ($LASTEXITCODE -ne 0) {
            throw "expo prebuild failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }

    $generatedAndroid = Join-Path $stage "android"
    if (-not (Test-Path $generatedAndroid)) {
        throw "expo prebuild did not create android/ in staging folder."
    }

    Stop-AndroidGradleDaemons $MobileDir
    Sync-AndroidFromStaging $generatedAndroid $androidDir
    Assert-FloraAndroidDevPackage $androidDir

    # /MIR wipe'ит android/libs; Gradle иначе лезет на GitHub за ffmpeg AAR.
    $repoRoot = Split-Path (Split-Path $MobileDir -Parent) -Parent
    Ensure-FfmpegAndroid $repoRoot $MobileDir

    try {
        Remove-LockedDirectory $stage
    }
    catch {
        Write-Host "warning: could not remove staging folder (safe to ignore): $($_.Exception.Message)"
    }
}

# The dev prebuild replaces apps/mobile/android with a generated project. Snapshot the
# working tree first (tracked native-shell sources, tests and uncommitted changes) and
# restore it after the install so the prebuild stays non-destructive.
function Backup-FloraAndroidProject {
    param([string]$MobileDir)
    $androidDir = Join-Path $MobileDir "android"
    if (-not (Test-Path -LiteralPath $androidDir)) { return $null }
    $backup = Join-Path $MobileDir (".prebuild-stage-backup-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
    New-Item -ItemType Directory -Path $backup -Force | Out-Null
    Write-Host "Backup android/ (working tree, incl. uncommitted files) ..."
    & robocopy $androidDir $backup /E /XD build .gradle .kotlin .cxx .idea /NFL /NDL /NJH /NJS /nc /ns /np /R:3 /W:1 | Out-Null
    if ($LASTEXITCODE -ge 8) {
        Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue
        throw "robocopy android backup failed with exit code $LASTEXITCODE"
    }
    return $backup
}

function Restore-FloraAndroidProject {
    param(
        [string]$MobileDir,
        [string]$BackupDir
    )
    if (-not $BackupDir -or -not (Test-Path -LiteralPath $BackupDir)) { return }
    $androidDir = Join-Path $MobileDir "android"
    Stop-AndroidGradleDaemons $MobileDir
    Write-Host "Restore android/ from backup (undo dev prebuild) ..."
    & robocopy $BackupDir $androidDir /MIR /E /XD build .gradle .kotlin .cxx .idea /NFL /NDL /NJH /NJS /nc /ns /np /R:10 /W:2 | Out-Null
    if ($LASTEXITCODE -ge 8) {
        throw "robocopy android restore failed with exit code $LASTEXITCODE; backup kept at $BackupDir"
    }
    Remove-Item -LiteralPath $BackupDir -Recurse -Force -ErrorAction SilentlyContinue
}
