#Requires -Version 5.1
<#
  Build + install Flora Dev (expo-dev-client) on USB device.
  Package: social.flora.mobile.dev — coexists with production Flora APK.

  Usage:
    .\scripts\mobile_install_debug_android.ps1
    .\scripts\mobile_install_debug_android.ps1 -ReplaceExisting
#>
param(
    [switch] $ReplaceExisting
)

$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "mobile_android_env.ps1")

$root = Split-Path $PSScriptRoot -Parent
$mobile = Join-Path $root "apps\mobile"
$devPackage = Get-FloraAndroidPackageId development

if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    throw "adb not found. Install Android SDK platform-tools and add to PATH."
}

& (Join-Path $PSScriptRoot "mobile_adb_reverse.ps1")
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$serial = Get-AdbDeviceSerial
Ensure-MobileEnvFile $mobile
Initialize-FloraAndroidBuildEnv -MobileDir $mobile -RepoRoot $root | Out-Null
Ensure-FfmpegAndroid $root $mobile
$hadFrcINative = Test-FrcIAndroidNativePresent $root
Ensure-FrcIAndroidNative $root
$frcINativeJustBuilt = -not $hadFrcINative
$hadFscpPushNative = Test-FscpSecurePushAndroidNativePresent $root
Ensure-FscpSecurePushAndroidNative $root
$fscpPushNativeJustBuilt = -not $hadFscpPushNative
$hadClientFfiNative = Test-FloraClientFfiAndroidNativePresent $root
Ensure-FloraClientFfiAndroidNative $root
$clientFfiJustBuilt = -not $hadClientFfiNative

$env:APP_VARIANT = "development"

$hasDevClient = Test-FloraDevClientInstalled

if ($hasDevClient -and -not $ReplaceExisting -and -not $frcINativeJustBuilt -and -not $fscpPushNativeJustBuilt -and -not $clientFfiJustBuilt) {
    Write-Host "Flora Dev already installed on $serial ($devPackage). Skipping Gradle build."
    Write-Host "Reinstall: .\scripts\mobile_install_debug_android.ps1 -ReplaceExisting"
    Write-Host "If FRI photos are blank, reinstall so libfrc_i_mobile_ffi.so is packaged into the APK."
    exit 0
}

if ($frcINativeJustBuilt -and $hasDevClient -and -not $ReplaceExisting) {
    Write-Host "FRC-I native was just built - reinstalling Flora Dev so .so is in the APK ..."
}

if ($clientFfiJustBuilt) {
    Write-Host "Flora client FFI native was just built - reinstalling Flora Dev so libflora_client_ffi.so is packaged and the v2 runtime (event 18 / command 21) is available on device ..."
}

if (($ReplaceExisting -or $frcINativeJustBuilt -or $fscpPushNativeJustBuilt -or $clientFfiJustBuilt) -and (Test-FloraPackageInstalled -Variant development)) {
    Write-Host "Removing existing Flora Dev ($devPackage) ..."
    Invoke-Adb uninstall $devPackage | Out-Null
}

Write-Host ""
Write-Host "================================================================"
Write-Host "  Building Flora Dev (debug dev-client APK)"
Write-Host "================================================================"
Write-Host "Device: $serial"
Write-Host "Package: $devPackage (production Flora APK is not touched)"
Write-Host "Metro: VS Code task Flora Social Android: debug (USB) or .\scripts\mobile_debug_android.ps1"
Write-Host ""

$env:FLORA_ADB_SERIAL = $serial
$env:ANDROID_SERIAL = $serial
$previousCi = $env:CI
$env:CI = "1"

Push-Location $mobile
try {
    Enter-FloraAndroidWorkspaceLock $mobile
    $androidBackup = $null
    try {
        $androidBackup = Backup-FloraAndroidProject $mobile
        Write-Host "expo prebuild (android, development variant) ..."
        Invoke-ExpoAndroidPrebuildClean $mobile
        # prebuild /MIR пересоздаёт android/ и стирает libs/*.aar — вернуть до Gradle.
        Ensure-FfmpegAndroid $root $mobile

        npx expo run:android --no-bundler
        if ($LASTEXITCODE -ne 0) {
            throw "expo run:android failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        if ($androidBackup) {
            Restore-FloraAndroidProject -MobileDir $mobile -BackupDir $androidBackup
        }
    }
}
finally {
    Remove-Item Env:APP_VARIANT -ErrorAction SilentlyContinue
    if ($null -eq $previousCi) {
        Remove-Item Env:CI -ErrorAction SilentlyContinue
    } else {
        $env:CI = $previousCi
    }
    Exit-FloraAndroidWorkspaceLock
    Pop-Location
}

if (-not (Test-FloraDevClientInstalled)) {
    throw "Install finished but Flora Dev not detected on device. Check Gradle output above."
}

Write-Host "Flora Dev installed. Next: VS Code task Flora Social Android: debug (USB) or .\scripts\mobile_debug_android.ps1"
