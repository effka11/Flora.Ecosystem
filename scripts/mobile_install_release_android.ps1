# Install standalone production APK built by native Gradle (no Metro required).
param(
    [string] $ApkPath = "",
    [string] $Serial = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$mobile = Join-Path $root "apps\mobile"
$defaultApk = Join-Path $mobile "android\app\build\outputs\apk\release\app-release.apk"

. (Join-Path $PSScriptRoot "mobile_android_env.ps1")

if ([string]::IsNullOrWhiteSpace($ApkPath)) {
    $ApkPath = $defaultApk
}
if (-not (Test-Path -LiteralPath $ApkPath)) {
    throw "APK not found: $ApkPath`nBuild first: cd apps\mobile\android && .\gradlew.bat :app:assembleRelease`nOr: .\scripts\mobile_release_android.ps1"
}

if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    throw "adb not found. Add Android SDK platform-tools to PATH."
}

Ensure-AdbReady
$deviceSerial = Resolve-AdbSerial -Preferred $Serial

Write-Host "Removing existing release app (if any) ..."
$uninstall = Invoke-Adb -ArgumentList @("-s", $deviceSerial, "uninstall", "social.flora.mobile")
if ($uninstall.ExitCode -ne 0) {
    Write-Host "No existing social.flora.mobile to remove."
}

Write-Host "Installing standalone release APK on $deviceSerial ..."
$install = Invoke-Adb -ArgumentList @("-s", $deviceSerial, "install", "-r", $ApkPath)
foreach ($line in $install.Output) {
    if (-not [string]::IsNullOrWhiteSpace($line)) { Write-Host $line }
}
if ($install.ExitCode -ne 0) {
    throw "adb install failed with exit code $($install.ExitCode)."
}

Write-Host "Done. Open Flora on the phone (no Metro / PC required)."
Write-Host "Launch: adb -s $deviceSerial shell am start -n social.flora.mobile/social.flora.mobile.shell.FloraShellActivity"
