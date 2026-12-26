#Requires -Version 5.1
<#
  Shared Android SDK/JDK + adb helpers for Flora Mobile native Android scripts.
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

function Resolve-AdbSerial {
    param([string] $Preferred = "")

    $result = Invoke-Adb devices
    if ($result.ExitCode -ne 0) {
        throw "adb devices failed with exit code $($result.ExitCode)."
    }
    $lines = @($result.Output | Select-Object -Skip 1 | Where-Object { $_.Trim() -ne "" })
    $authorized = @(
        $lines | Where-Object { $_ -match "\tdevice$" } | ForEach-Object { ($_ -split "`t")[0] }
    )
    $unauthorized = @($lines | Where-Object { $_ -match "\tunauthorized$" })

    $candidate = $Preferred
    if ([string]::IsNullOrWhiteSpace($candidate)) { $candidate = $env:FLORA_ADB_SERIAL }
    if ([string]::IsNullOrWhiteSpace($candidate)) { $candidate = $env:ANDROID_SERIAL }
    if (-not [string]::IsNullOrWhiteSpace($candidate)) {
        $candidate = $candidate.Trim()
        if ($authorized -notcontains $candidate) {
            $available = if ($authorized.Count -gt 0) { $authorized -join ", " } else { "(none)" }
            throw "Android device '$candidate' is not connected/authorized. adb devices: $available"
        }
        return $candidate
    }

    if ($authorized.Count -eq 0 -and $unauthorized.Count -gt 0) {
        throw @"
Phone is connected but NOT authorized for USB debugging.

On the phone:
1. Unlock the screen
2. Look for "Allow USB debugging?" / RSA fingerprint dialog
3. Tap Allow (optionally "Always allow from this computer")

If no dialog appears:
- Developer options -> Revoke USB debugging authorizations
- Unplug USB, plug back in
- Or run: adb kill-server
  then: adb devices

Expected: adb devices  ->  <serial>    device
"@
    }
    if ($authorized.Count -eq 0) {
        throw @"
Phone not visible in adb.
1. USB cable with data (not charge-only)
2. Developer options -> USB debugging ON
3. Accept RSA prompt on phone
4. Check: adb devices  ->  <serial>    device
"@
    }
    if ($authorized.Count -gt 1) {
        Write-Warning "Multiple devices; using first: $($authorized[0])"
    }
    return $authorized[0]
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
    return ($dump -match "social\.flora\.mobile\.shell\.FloraShellActivity")
}

function Ensure-FfmpegAndroid([string]$repoRoot, [string]$mobileDir) {
    $aarName = "ffmpeg-kit-full-gpl.aar"
    $minBytes = 5000000
    $target = Join-Path $mobileDir "android\libs\$aarName"
    $vendor = Join-Path $mobileDir "vendor\$aarName"

    if ((Test-Path -LiteralPath $target) -and ((Get-Item -LiteralPath $target).Length -ge $minBytes)) {
        Write-Host "ffmpeg-kit AAR present: $target"
        return
    }
    if ((Test-Path -LiteralPath $vendor) -and ((Get-Item -LiteralPath $vendor).Length -ge $minBytes)) {
        New-Item -ItemType Directory -Force -Path (Split-Path $target -Parent) | Out-Null
        Copy-Item -LiteralPath $vendor -Destination $target -Force
        Write-Host "ffmpeg-kit AAR copied from vendor: $target"
        return
    }
    throw "Missing $target. Place $aarName in apps/mobile/android/libs/ (or apps/mobile/vendor/)."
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
        throw "Missing $gradle. apps/mobile/android must be the native Kotlin/Compose Gradle project."
    }

    $content = Get-Content -LiteralPath $gradle -Raw
    if ($content -notmatch 'applicationId\s+[''"]social\.flora\.mobile[''"]') {
        throw "apps/mobile/android/app/build.gradle is not the Flora release project (expected applicationId social.flora.mobile)."
    }
    if ($content -notmatch "com\.google\.gms\.google-services") {
        throw "android/app/build.gradle missing google-services plugin - FCM push will not work."
    }
}

function Stop-AndroidGradleDaemons {
    param([string]$MobileDir)
    $androidDir = Join-Path $MobileDir "android"
    $gradlew = Join-Path $androidDir "gradlew.bat"
    if (-not (Test-Path $gradlew)) { return }
    Write-Host "Stopping Gradle daemons (unlock android/build) ..."
    Push-Location $androidDir
    try {
        & .\gradlew.bat --stop 2>$null | Out-Null
    }
    finally {
        Pop-Location
    }
    Start-Sleep -Seconds 2
}
