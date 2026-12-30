#Requires -Version 5.1
<#
  Build + install Flora Dev (native Kotlin/Compose debug APK) on USB device.
  Package: social.flora.mobile.dev — coexists with production Flora APK (social.flora.mobile).

  Usage:
    .\scripts\mobile_install_debug_android.ps1
    .\scripts\mobile_install_debug_android.ps1 -ReplaceExisting
    .\scripts\mobile_install_debug_android.ps1 -Serial RFCY11L8FDL
#>
param(
    [switch] $ReplaceExisting,
    [string] $Serial = ""
)

$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "mobile_android_env.ps1")

$root = Split-Path $PSScriptRoot -Parent
$mobile = Join-Path $root "apps\mobile"
$androidDir = Join-Path $mobile "android"
$gradlew = Join-Path $androidDir "gradlew.bat"
$devPackage = Get-FloraAndroidPackageId development

if (-not (Test-Path -LiteralPath $gradlew)) {
    throw "Missing $gradlew. apps/mobile/android must be the native Kotlin/Compose Gradle project."
}
if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    throw "adb not found. Install Android SDK platform-tools and add to PATH."
}

$previousCi = $env:CI
try {
    Ensure-AdbReady
    $deviceSerial = Resolve-AdbSerial -Preferred $Serial
    $env:FLORA_ADB_SERIAL = $deviceSerial
    $env:ANDROID_SERIAL = $deviceSerial

    Initialize-FloraAndroidBuildEnv -MobileDir $mobile -RepoRoot $root | Out-Null
    Ensure-FfmpegAndroid $root $mobile

    # Rust .so are prebuilt into modules/*/android/src/main/jniLibs. Debug install stays fast:
    # warn when a lib looks stale instead of running cargo-ndk here.
    $staleNative = @()
    if (-not (Test-FrcIAndroidNativePresent $root)) {
        $staleNative += "libfrc_i_mobile_ffi.so -> scripts\build_frc_i_mobile_android.ps1"
    }
    if (-not (Test-FscpSecurePushAndroidNativePresent $root)) {
        $staleNative += "libfscp_mobile_ffi.so -> scripts\build_fscp_mobile_android.ps1"
    }
    if (-not (Test-FloraClientFfiAndroidNativePresent $root)) {
        $staleNative += "libflora_client_ffi.so -> apps\mobile\scripts\build_flora_client_ffi_android.ps1"
    }
    if ($staleNative.Count -gt 0) {
        Write-Warning "Native .so look older than Rust sources (rebuild separately if needed): $($staleNative -join '; ')"
    }

    & (Join-Path $PSScriptRoot "mobile_adb_reverse.ps1") -Serial $deviceSerial
    if ($LASTEXITCODE -ne 0) { throw "adb reverse failed (exit $LASTEXITCODE)." }

    if ($ReplaceExisting -and (Test-FloraPackageInstalled -Variant development)) {
        Write-Host "Removing existing Flora Dev ($devPackage) and its app data ..."
        $uninstall = Invoke-Adb -ArgumentList @("-s", $deviceSerial, "uninstall", $devPackage)
        if ($uninstall.ExitCode -ne 0) {
            $detail = ($uninstall.Output -join "`n")
            throw "adb uninstall $devPackage failed (exit $($uninstall.ExitCode)): $detail"
        }
    }

    Write-Host ""
    Write-Host "================================================================"
    Write-Host "  Building Flora Dev (native debug APK)"
    Write-Host "================================================================"
    Write-Host "Device: $deviceSerial"
    Write-Host "Package: $devPackage (production Flora APK is not touched)"
    Write-Host "Gradle: apps\mobile\android :app:assembleDebug"
    Write-Host ""

    $env:CI = "1"
    Push-Location $androidDir
    try {
        Enter-FloraAndroidWorkspaceLock $mobile
        try {
            $maxAttempts = 3
            $built = $false
            for ($attempt = 1; $attempt -le $maxAttempts; $attempt++) {
                Write-Host "gradle :app:assembleDebug (attempt $attempt/$maxAttempts) ..."
                & .\gradlew.bat :app:assembleDebug --console=plain
                if ($LASTEXITCODE -eq 0) {
                    $built = $true
                    break
                }
                if ($attempt -lt $maxAttempts) {
                    Write-Host "Gradle failed; retrying in 5s (Windows output locks) ..."
                    Stop-AndroidGradleDaemons $mobile
                    Start-Sleep -Seconds 5
                }
            }
            if (-not $built) {
                throw "Gradle :app:assembleDebug failed after $maxAttempts attempts."
            }
        }
        finally {
            Exit-FloraAndroidWorkspaceLock
        }
    }
    finally {
        Pop-Location
    }

    $apkPath = Join-Path $androidDir "app\build\outputs\apk\debug\app-debug.apk"
    if (-not (Test-Path -LiteralPath $apkPath)) {
        throw "Debug APK not found after Gradle build: $apkPath"
    }

    Write-Host "Installing $devPackage on $deviceSerial ..."
    $install = Invoke-Adb -ArgumentList @("-s", $deviceSerial, "install", "-r", $apkPath)
    foreach ($line in $install.Output) {
        if (-not [string]::IsNullOrWhiteSpace($line)) { Write-Host $line }
    }
    if ($install.ExitCode -ne 0) {
        throw "adb install failed with exit code $($install.ExitCode)."
    }

    if (-not (Test-FloraDevClientInstalled)) {
        throw "Install finished but Flora Dev ($devPackage) not detected on $deviceSerial. Check adb output above."
    }

    Write-Host "Flora Dev installed on $deviceSerial ($devPackage)."
    Write-Host "API: http://localhost:5290 via adb reverse tcp:5290 tcp:5290 (active)."
    Write-Host "Launch: adb -s $deviceSerial shell am start -n $devPackage/social.flora.mobile.shell.FloraShellActivity"
}
finally {
    if ($null -eq $previousCi) {
        Remove-Item Env:CI -ErrorAction SilentlyContinue
    } else {
        $env:CI = $previousCi
    }
}
