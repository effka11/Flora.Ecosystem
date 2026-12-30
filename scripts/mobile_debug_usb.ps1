#Requires -Version 5.1
<#
  Flora Android — USB debug for the native Kotlin/Compose app (no Metro/Expo).
  - rebuilds and installs Flora Dev debug APK (social.flora.mobile.dev) on every run
    (-ReplaceExistingDev also clears the app data before installing)
  - adb reverse tcp:5290 -> flora-api on localhost:5290
  - launches FloraShellActivity on the device

  Full stack (DB + flora-api + build + install + launch): mobile_debug_android.ps1
#>
param(
    [switch] $ReplaceExistingDev,
    [string] $Serial = ""
)

$ErrorActionPreference = "Stop"

. (Join-Path $PSScriptRoot "mobile_android_env.ps1")

if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    throw "adb not found. Install Android SDK platform-tools and add to PATH."
}

Ensure-AdbReady
$deviceSerial = Resolve-AdbSerial -Preferred $Serial
$env:FLORA_ADB_SERIAL = $deviceSerial
$env:ANDROID_SERIAL = $deviceSerial

$devPackage = Get-FloraAndroidPackageId development
$launcher = "social.flora.mobile.shell.FloraShellActivity"

if ($ReplaceExistingDev) {
    Write-Host "Rebuilding and reinstalling Flora Dev ($devPackage) on $deviceSerial (-ReplaceExistingDev) ..."
} else {
    Write-Host "Rebuilding and installing Flora Dev ($devPackage) on $deviceSerial ..."
}
$installParams = @{ Serial = $deviceSerial }
if ($ReplaceExistingDev) { $installParams["ReplaceExisting"] = $true }
& (Join-Path $PSScriptRoot "mobile_install_debug_android.ps1") @installParams
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

& (Join-Path $PSScriptRoot "mobile_adb_reverse.ps1") -Serial $deviceSerial
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host ""
Write-Host "================================================================"
Write-Host "  Flora Dev (native Android) on $deviceSerial"
Write-Host "================================================================"
Write-Host "Package: $devPackage -> $launcher"
Write-Host "API: flora-api :5290 via adb reverse (debug FLORA_API_ORIGIN=http://localhost:5290)."
Write-Host ""

Write-Host "Launching Flora Dev ..."
$launch = Invoke-Adb -ArgumentList @("-s", $deviceSerial, "shell", "am", "start", "-n", "$devPackage/$launcher")
foreach ($line in $launch.Output) {
    if (-not [string]::IsNullOrWhiteSpace($line)) { Write-Host $line }
}
if ($launch.ExitCode -ne 0) {
    throw "Failed to launch $devPackage/$launcher (exit $($launch.ExitCode))."
}

Write-Host "Flora Dev launched. Logs: adb -s $deviceSerial logcat"
