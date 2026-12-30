#Requires -Version 5.1
<#
  Android debug build + install + launch on USB device (native Kotlin/Compose, no Expo/Metro).
  One-shot with DB + flora-api :5290: mobile_debug_android.ps1.
#>
param(
    [switch] $ReplaceExisting,
    [string] $Serial = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$mobile = Join-Path $root "apps\mobile"

. (Join-Path $PSScriptRoot "mobile_android_env.ps1")

if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    throw "adb not found. Install Android SDK platform-tools and add to PATH."
}

Ensure-AdbReady
$deviceSerial = Resolve-AdbSerial -Preferred $Serial
$env:FLORA_ADB_SERIAL = $deviceSerial
$env:ANDROID_SERIAL = $deviceSerial

$installParams = @{ Serial = $deviceSerial }
if ($ReplaceExisting) { $installParams["ReplaceExisting"] = $true }
& (Join-Path $PSScriptRoot "mobile_install_debug_android.ps1") @installParams
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$devPackage = Get-FloraAndroidPackageId development
$launcher = "social.flora.mobile.shell.FloraShellActivity"
$launch = Invoke-Adb -ArgumentList @("-s", $deviceSerial, "shell", "am", "start", "-n", "$devPackage/$launcher")
if ($launch.ExitCode -ne 0) {
    $detail = ($launch.Output -join "`n")
    throw "Failed to launch $devPackage/$launcher on $deviceSerial (exit $($launch.ExitCode)): $detail"
}

Write-Host "Flora Dev launched on $deviceSerial."
