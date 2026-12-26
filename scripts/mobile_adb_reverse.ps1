#Requires -Version 5.1
<#
  adb reverse for Flora Mobile USB debug: flora-api 5290.
  Native debug builds point at http://localhost:5290 (BuildConfig.FLORA_API_ORIGIN).
  Used from mobile_install_debug_android.ps1, mobile_debug_usb.ps1 and VS Code tasks.
#>
param(
    [string] $Serial = ""
)

$ErrorActionPreference = "Stop"

. (Join-Path $PSScriptRoot "mobile_android_env.ps1")

if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    throw "adb not found. Install Android SDK platform-tools and add to PATH."
}

Ensure-AdbReady
$deviceSerial = Resolve-AdbSerial -Preferred $Serial

Write-Host "Device: $deviceSerial"
$reverse5290 = Invoke-Adb -ArgumentList @("-s", $deviceSerial, "reverse", "tcp:5290", "tcp:5290")
if ($reverse5290.ExitCode -ne 0) {
    $detail = ($reverse5290.Output -join "`n")
    throw "adb reverse tcp:5290 failed (exit $($reverse5290.ExitCode)): $detail"
}

Write-Host "USB reverse OK: flora-api 5290"
