# Production Android release (APK + AAB) via native Gradle in apps/mobile/android.
param(
    [switch] $BroadcastUpdate,
    [switch] $PublishChannel,
    # Deprecated alias for -PublishChannel (GitHub Releases no longer used for APK).
    [switch] $PublishGitHub,
    # Deprecated no-op: dist/ always gets one flora_social_<version>.apk.
    [switch] $SocialApkName
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent

$FloraApkChannelOrigin = "https://social.flora-s.net"
$FloraApkChannelBase = "$FloraApkChannelOrigin/apk"
$FloraApkChannelRemoteDir = "/var/www/flora-apk"
$FloraApkChannelLatestJson = "flora.social-android-update.json"
$FloraApkChannelReleasesJson = "releases.json"

if ($PublishGitHub -and -not $PublishChannel) {
    Write-Warning "-PublishGitHub is deprecated; publishing to Flora APK channel (-PublishChannel)."
    $PublishChannel = $true
}

function Test-AndroidSdkPath([string]$path) {
    if ([string]::IsNullOrWhiteSpace($path)) { return $false }
    return (Test-Path (Join-Path $path "platform-tools"))
}

$sdk = @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, (Join-Path $env:LOCALAPPDATA "Android\Sdk")) |
    Where-Object { Test-AndroidSdkPath $_ } | Select-Object -First 1
if (-not $sdk) { throw "Android SDK not found. Install Android Studio." }

$jdk = @(
    "$env:ProgramFiles\Android\Android Studio\jbr",
    "${env:ProgramFiles(x86)}\Android\Android Studio\jbr"
) | Where-Object { Test-Path (Join-Path $_ "bin\java.exe") } | Select-Object -First 1
if (-not $jdk) { throw "Android Studio JBR (JDK 21) not found." }

$mobile = Join-Path $root "apps\mobile"
$androidDir = Join-Path $mobile "android"
$gradlew = Join-Path $androidDir "gradlew.bat"
if (-not (Test-Path -LiteralPath $gradlew)) {
    throw "Missing $gradlew. apps/mobile/android must be the native Kotlin/Compose Gradle project."
}

$env:ANDROID_HOME = $sdk
$env:ANDROID_SDK_ROOT = $sdk
$env:JAVA_HOME = $jdk
$env:Path = "$jdk\bin;" + $env:Path

$buildPlayAab = $env:FLORA_ANDROID_BUILD_AAB -eq "1"
if ($buildPlayAab) {
    # Play artifact: no sideload update manifest / channel publish.
    $env:FLORA_DISABLE_SIDELOAD_UPDATES = "1"
}
$nativeBuildMode = if ($env:FLORA_DISABLE_SIDELOAD_UPDATES -eq "1") { "play" } else { "sideload" }
if ($PublishChannel -and $nativeBuildMode -eq "play") {
    throw "-PublishChannel requires a sideload APK build. Unset FLORA_ANDROID_BUILD_AAB / FLORA_DISABLE_SIDELOAD_UPDATES."
}
Write-Host "Android native mode: $nativeBuildMode"
Write-Host "Release API origin: https://social.flora-s.net (BuildConfig.FLORA_API_ORIGIN in app/build.gradle)"

. (Join-Path $PSScriptRoot "mobile_flora_version.ps1")
. (Join-Path $PSScriptRoot "patch_release_gradle_props.ps1")
. (Join-Path $PSScriptRoot "mobile_android_env.ps1")
Ensure-FrcIAndroidNative $root
Ensure-FscpSecurePushAndroidNative $root

function Stop-AndroidGradleDaemons([string]$androidDir) {
    $gradlew = Join-Path $androidDir "gradlew.bat"
    if (-not (Test-Path $gradlew)) { return }
    Write-Host "stopping Gradle daemons ..."
    Push-Location $androidDir
    try {
        & .\gradlew.bat --stop 2>$null | Out-Null
    }
    finally {
        Pop-Location
    }
    Start-Sleep -Seconds 2
}

function Get-FloraSha256Hex([string]$path) {
    $stream = [System.IO.File]::OpenRead($path)
    try {
        $sha = [System.Security.Cryptography.SHA256]::Create()
        try {
            $hash = $sha.ComputeHash($stream)
        }
        finally {
            $sha.Dispose()
        }
    }
    finally {
        $stream.Dispose()
    }
    return ([System.BitConverter]::ToString($hash) -replace "-", "").ToLowerInvariant()
}

function Assert-GoogleServicesInAndroid([string]$androidDir) {
    $googleServices = Join-Path $androidDir "app\google-services.json"
    if (-not (Test-Path $googleServices)) {
        throw "Missing $googleServices - FCM push will not work. Re-run release after google-services.json is present."
    }
    $gradle = Join-Path $androidDir "app\build.gradle"
    $content = Get-Content $gradle -Raw
    if ($content -notmatch "com\.google\.gms\.google-services") {
        throw "android/app/build.gradle missing google-services plugin - FCM push will not work."
    }
    Write-Host "google-services.json + Gradle plugin: OK"
}

function Assert-FloraNativeSplash([string]$androidDir) {
    $splash = Join-Path $androidDir "app\src\main\res\drawable-xxhdpi\splashscreen_logo.png"
    if (-not (Test-Path -LiteralPath $splash)) {
        throw "Missing native splash: $splash"
    }
    $bytes = [System.IO.File]::ReadAllBytes($splash)
    if ($bytes.Length -lt 4096) {
        throw "splashscreen_logo.png looks too small ($($bytes.Length) bytes)."
    }
    Write-Host "native splash OK: $splash"
}

# Root `version` (products.social) is the version SoT; app/build.gradle holds versionCode/versionName.
# Patch versionName when it drifts and return the numeric versionCode for the update manifest.
function Sync-FloraAndroidGradleVersion([string]$androidDir, [string]$expectedVersion) {
    $gradlePath = Join-Path $androidDir "app\build.gradle"
    if (-not (Test-Path -LiteralPath $gradlePath)) {
        throw "Missing $gradlePath"
    }
    $content = [System.IO.File]::ReadAllText($gradlePath)
    $nameMatch = [regex]::Match($content, '(?m)^[ \t]*versionName[ \t]+"([^"]*)"[ \t]*\r?$')
    if (-not $nameMatch.Success) {
        throw "app/build.gradle has no versionName `"...`" line in defaultConfig"
    }
    $currentName = $nameMatch.Groups[1].Value
    if ($currentName -ne $expectedVersion) {
        Write-Host "sync versionName in app/build.gradle: $currentName -> $expectedVersion (version.products.social)"
        $replacement = '$1"' + $expectedVersion + '"'
        $content = [regex]::Replace($content, '(?m)^([ \t]*versionName[ \t]+)"[^"]*"', $replacement)
        $utf8NoBom = New-Object System.Text.UTF8Encoding $false
        [System.IO.File]::WriteAllText($gradlePath, $content, $utf8NoBom)
    }
    else {
        Write-Host "app/build.gradle versionName matches version.products.social: $currentName"
    }

    $codeMatch = [regex]::Match($content, '(?m)^[ \t]*versionCode[ \t]+(\d+)[ \t]*\r?$')
    if (-not $codeMatch.Success) {
        throw "app/build.gradle has no numeric versionCode line in defaultConfig"
    }
    $versionCode = [int]$codeMatch.Groups[1].Value
    if ($versionCode -lt 1) {
        throw "apps/mobile/android/app/build.gradle versionCode must be a positive integer"
    }
    Write-Host "app/build.gradle versionCode: $versionCode"
    return $versionCode
}

# Native release APK must not carry Expo/React Native/Hermes/JS; it must carry our .so + launcher.
function Assert-FloraNativeReleaseApk([string]$apkPath) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $entries = @()
    $zip = [System.IO.Compression.ZipFile]::OpenRead($apkPath)
    try {
        $entries = @($zip.Entries | ForEach-Object { $_.FullName -replace '\\', '/' })
    }
    finally {
        $zip.Dispose()
    }

    $forbidden = @($entries | Where-Object {
        $_ -match '(?i)(^|/)libhermes' -or
        $_ -match '(?i)(^|/)libreact' -or
        $_ -match '(?i)(^|/)libexpo' -or
        $_ -match '(?i)(^|/)assets/index\.android\.bundle$' -or
        $_ -match '(?i)\.jsbundle$' -or
        $_ -match '(?i)\.js$'
    })
    if ($forbidden.Count -gt 0) {
        throw "Release APK contains Expo/React Native/JS artifacts: $($forbidden -join ', ')"
    }

    $requiredLibs = @(
        "lib/arm64-v8a/libflora_client_ffi.so",
        "lib/arm64-v8a/libflora_ffi_jni.so",
        "lib/arm64-v8a/libflora_fscp_jni.so",
        "lib/arm64-v8a/libfrc_i_mobile_ffi.so",
        "lib/arm64-v8a/libfscp_mobile_ffi.so"
    )
    $missingLibs = @($requiredLibs | Where-Object { $entries -notcontains $_ })
    if ($missingLibs.Count -gt 0) {
        throw "Release APK is missing native libraries: $($missingLibs -join ', ')"
    }

    $launcherFound = $false
    $zip = [System.IO.Compression.ZipFile]::OpenRead($apkPath)
    try {
        $dexEntries = @($zip.Entries | Where-Object { ($_.FullName -replace '\\', '/') -match '(?i)^classes\d*\.dex$' })
        if ($dexEntries.Count -eq 0) {
            throw "Release APK contains no classes.dex"
        }
        foreach ($entry in $dexEntries) {
            $stream = $entry.Open()
            try {
                $reader = New-Object System.IO.StreamReader($stream, [System.Text.Encoding]::ASCII)
                try {
                    $text = $reader.ReadToEnd()
                }
                finally {
                    $reader.Dispose()
                }
            }
            finally {
                $stream.Dispose()
            }
            if ($text.Contains("FloraShellActivity")) {
                $launcherFound = $true
                break
            }
        }
    }
    finally {
        $zip.Dispose()
    }
    if (-not $launcherFound) {
        throw "Release APK has no FloraShellActivity launcher class in classes.dex"
    }

    $soCount = @($entries | Where-Object { $_ -match '(?i)^lib/.+\.so$' }).Count
    Write-Host "Release APK native check OK: no Expo/RN/Hermes/JS, $soCount .so entries, FloraShellActivity present"

    $tsFree = Join-Path $root "tools\check_android_ts_free.mjs"
    if ((Get-Command node -ErrorAction SilentlyContinue) -and (Test-Path -LiteralPath $tsFree)) {
        Write-Host "optional gate: node tools/check_android_ts_free.mjs --apk ..."
        & node $tsFree --root $root --apk $apkPath
        if ($LASTEXITCODE -ne 0) {
            throw "tools/check_android_ts_free.mjs rejected the release APK (exit $LASTEXITCODE)."
        }
    }
}

function Invoke-GradleRelease([string]$androidDir) {
    $targets = @(":app:assembleRelease", ":app:bundleRelease")

    $maxAttempts = 3
    for ($attempt = 1; $attempt -le $maxAttempts; $attempt++) {
        Write-Host "gradle $($targets -join ' ') (attempt $attempt/$maxAttempts) ..."
        Push-Location $androidDir
        try {
            & .\gradlew.bat @targets --no-daemon
            if ($LASTEXITCODE -eq 0) { return }
        }
        finally {
            Pop-Location
        }

        if ($attempt -lt $maxAttempts) {
            Write-Host "Gradle failed; retrying in 8s (often Windows locks APK/AAB during packaging) ..."
            Stop-AndroidGradleDaemons $androidDir
            Start-Sleep -Seconds 8
        }
    }

    throw "Gradle release build failed after $maxAttempts attempts (last task often :app:packageRelease on Windows)."
}

Push-Location $mobile
try {
    Remove-Item Env:APP_VARIANT -ErrorAction SilentlyContinue

    $apkVersion = Get-FloraMobileVersion $root
    Write-Host "release version: $apkVersion (version.products.social)"
    $versionCode = Sync-FloraAndroidGradleVersion $androidDir $apkVersion

    # Serialized with the dev scripts: both build apps/mobile/android.
    Enter-FloraAndroidWorkspaceLock $mobile
    try {
        Assert-FloraNativeSplash $androidDir
        Assert-GoogleServicesInAndroid $androidDir

        $localProps = Join-Path $androidDir "local.properties"
        $gradleSdk = ($sdk -replace '\\', '/').Trim()
        [System.IO.File]::WriteAllText($localProps, "sdk.dir=$gradleSdk`n", [System.Text.Encoding]::ASCII)

        Invoke-ReleaseGradlePropertiesPatch -AndroidDir $androidDir

        Assert-FloraAndroidReleaseProject $androidDir
        Invoke-GradleRelease $androidDir
    }
    finally {
        Exit-FloraAndroidWorkspaceLock
    }

    $apkPath = Join-Path $androidDir "app\build\outputs\apk\release\app-release.apk"
    $aabPath = Join-Path $androidDir "app\build\outputs\bundle\release\app-release.aab"
    $apk = if (Test-Path -LiteralPath $apkPath) { Get-Item -LiteralPath $apkPath } else { $null }
    $aab = if (Test-Path -LiteralPath $aabPath) { Get-Item -LiteralPath $aabPath } else { $null }
    $distApk = $null
    $updateManifestPath = $null

    if ($apk) {
        Assert-FloraNativeReleaseApk $apk.FullName

        $distDir = Join-Path $mobile "dist"
        New-Item -ItemType Directory -Force -Path $distDir | Out-Null
        Get-ChildItem -LiteralPath $distDir -Force | Remove-Item -Recurse -Force
        $distApk = Get-FloraAndroidDistApkPath $mobile $root
        Copy-Item -LiteralPath $apk.FullName -Destination $distApk -Force
        Write-Host "APK (build): $($apk.FullName)"
        Write-Host "APK (copy for install): $distApk"

        if ($nativeBuildMode -eq "sideload") {
            $apkItem = Get-Item -LiteralPath $distApk
            $sha256 = Get-FloraSha256Hex $distApk
            $canonicalFileName = Get-FloraAndroidApkFileName $root
            # 0.12 clients only trust flora.social-v…-android[-{sha8}].apk in apkUrl.
            # Publish mirrors the single dist APK to canonical + legacy remote names.
            $sha8 = $sha256.Substring(0, 8)
            $legacyHashedFileName = Get-FloraAndroidLegacyApkFileName $root $sha8
            $legacyApkUrl = "$FloraApkChannelBase/$legacyHashedFileName"
            $updateManifest = [ordered]@{
                version      = $apkVersion
                versionCode  = $versionCode
                apkFileName  = $legacyHashedFileName
                apkUrl       = $legacyApkUrl
                sha256       = $sha256
                sizeBytes    = [int64]$apkItem.Length
            }
            $updateManifestPath = Join-Path $root (Join-Path "artifacts" (Join-Path "mobile" $FloraApkChannelLatestJson))
            New-Item -ItemType Directory -Force -Path (Split-Path $updateManifestPath -Parent) | Out-Null
            $json = ($updateManifest | ConvertTo-Json -Depth 4) + "`n"
            $utf8NoBom = New-Object System.Text.UTF8Encoding $false
            [System.IO.File]::WriteAllText($updateManifestPath, $json, $utf8NoBom)
            Write-Host "Update manifest: $updateManifestPath (versionCode=$versionCode, sizeBytes=$($apkItem.Length))"
            Write-Host "APK: $distApk"
            Write-Host "APK channel name: $canonicalFileName / $legacyHashedFileName"
        }
        else {
            Remove-Item -LiteralPath (Join-Path $distDir $FloraApkChannelLatestJson) -Force -ErrorAction SilentlyContinue
            Remove-Item -LiteralPath (Join-Path $root (Join-Path "artifacts" (Join-Path "mobile" $FloraApkChannelLatestJson))) -Force -ErrorAction SilentlyContinue
            Write-Host "Play-mode APK: update manifest intentionally not generated."
        }
    }
    if ($aab) {
        Write-Host "AAB: $($aab.FullName)"
    }
    if (-not $apk -and -not $aab) {
        throw "Release build produced neither app-release.apk nor app-release.aab under $androidDir\app\build\outputs\."
    }
}
finally {
    Pop-Location
}

if ($PublishChannel) {
    if (-not $distApk -or -not (Test-Path -LiteralPath $distApk)) {
        throw "-PublishChannel requires a built APK at dist/"
    }
    $updateManifestPath = Join-Path $root (Join-Path "artifacts" (Join-Path "mobile" $FloraApkChannelLatestJson))
    if (-not (Test-Path -LiteralPath $updateManifestPath)) {
        throw "-PublishChannel requires $updateManifestPath (sideload build generates it)."
    }

    function Resolve-FloraSshKeyPath([string]$RawPath) {
        $path = $RawPath.Trim().Trim('"')
        if ([string]::IsNullOrWhiteSpace($path)) { return "" }
        if ($path.StartsWith("~")) {
            $path = Join-Path $env:USERPROFILE $path.Substring(1).TrimStart("\", "/")
        }
        return $path
    }

    function New-FloraSshTransportOpts([string]$IdentityKey) {
        $parts = @(
            "-o", "BatchMode=yes",
            "-o", "StrictHostKeyChecking=accept-new",
            "-o", "ConnectTimeout=30"
        )
        if ($IdentityKey -and (Test-Path -LiteralPath $IdentityKey)) {
            $parts += @("-i", $IdentityKey)
        }
        return $parts
    }

    $server = $env:FLORA_DEPLOY_HOST
    if ([string]::IsNullOrWhiteSpace($server)) {
        $server = (Read-Host "VPS IP or hostname for APK channel").Trim()
    }
    if ([string]::IsNullOrWhiteSpace($server)) {
        throw "Server host required: set FLORA_DEPLOY_HOST or enter at prompt."
    }

    $user = if ($env:FLORA_DEPLOY_USER) { $env:FLORA_DEPLOY_USER.Trim() } else { "root" }
    $sshKeyEnv = if ($null -ne $env:FLORA_SSH_KEY) { $env:FLORA_SSH_KEY } else { "" }
    $identityFile = Resolve-FloraSshKeyPath $sshKeyEnv
    if ([string]::IsNullOrWhiteSpace($identityFile)) {
        $defaultKey = Join-Path $env:USERPROFILE ".ssh\id_ed25519_flora"
        if (Test-Path -LiteralPath $defaultKey) { $identityFile = $defaultKey }
    }

    $sshBase = @(New-FloraSshTransportOpts -IdentityKey $identityFile)
    $remoteTarget = "${user}@${server}"
    $apkFileName = Get-FloraAndroidApkFileName $root
    $manifestObj = Get-Content -LiteralPath $updateManifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $publishedAt = [DateTime]::UtcNow.ToString("o")
    $tmpLocal = Join-Path $env:TEMP ("flora-apk-channel-" + [guid]::NewGuid().ToString("n"))
    New-Item -ItemType Directory -Path $tmpLocal | Out-Null

    try {
        Write-Host ""
        Write-Host "Publishing APK channel → ${FloraApkChannelBase}/ (${remoteTarget}:${FloraApkChannelRemoteDir}) ..."

        & ssh @sshBase $remoteTarget "mkdir -p $FloraApkChannelRemoteDir"
        if ($LASTEXITCODE -ne 0) { throw "ssh mkdir failed (exit $LASTEXITCODE)" }

        $canonicalFileName = Get-FloraAndroidApkFileName $root
        $legacyHashedFileName = [string]$manifestObj.apkFileName
        if ($legacyHashedFileName -notmatch '^flora\.social-v.+-android') {
            throw "Update manifest apkFileName must be the 0.12 flora.social mirror, got '$legacyHashedFileName'"
        }
        $legacyPlainFileName = Get-FloraAndroidLegacyApkFileName $root
        $uploadNames = @($canonicalFileName, $legacyHashedFileName, $legacyPlainFileName) |
            Where-Object { -not [string]::IsNullOrWhiteSpace($_) } |
            Select-Object -Unique
        if (-not (Test-Path -LiteralPath $distApk)) {
            throw "Missing channel APK $distApk"
        }
        foreach ($name in $uploadNames) {
            $remoteApk = "${remoteTarget}:${FloraApkChannelRemoteDir}/$name"
            Write-Host "Uploading APK $name ..."
            & scp @sshBase $distApk $remoteApk
            if ($LASTEXITCODE -ne 0) { throw "scp APK $name failed (exit $LASTEXITCODE)" }
        }

        $remoteLatest = "${remoteTarget}:${FloraApkChannelRemoteDir}/$FloraApkChannelLatestJson"
        Write-Host "Uploading $FloraApkChannelLatestJson ..."
        & scp @sshBase $updateManifestPath $remoteLatest
        if ($LASTEXITCODE -ne 0) { throw "scp update.json failed (exit $LASTEXITCODE)" }

        $localReleases = Join-Path $tmpLocal $FloraApkChannelReleasesJson
        $remoteReleasesPath = "${FloraApkChannelRemoteDir}/$FloraApkChannelReleasesJson"
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        try {
            & scp @sshBase "${remoteTarget}:${remoteReleasesPath}" $localReleases 2>$null
        }
        finally {
            $ErrorActionPreference = $prevEap
        }

        $existing = @()
        if (Test-Path -LiteralPath $localReleases) {
            try {
                $catalog = Get-Content -LiteralPath $localReleases -Raw -Encoding UTF8 | ConvertFrom-Json
                if ($catalog.releases) { $existing = @($catalog.releases) }
            }
            catch {
                Write-Warning "Existing releases.json unreadable; starting fresh. $($_.Exception.Message)"
                $existing = @()
            }
        }

        $newEntry = [ordered]@{
            version      = [string]$manifestObj.version
            versionCode  = [int]$manifestObj.versionCode
            apkFileName  = $apkFileName
            apkUrl       = "$FloraApkChannelBase/$apkFileName"
            sha256       = ([string]$manifestObj.sha256).ToLowerInvariant()
            sizeBytes    = [int64]$manifestObj.sizeBytes
            publishedAt  = $publishedAt
        }
        $merged = @($newEntry) + @($existing | Where-Object { ([string]$_.version).Trim() -ne [string]$manifestObj.version })
        $outCatalog = [ordered]@{
            updatedAt = $publishedAt
            releases  = @($merged)
        }
        $utf8NoBom = New-Object System.Text.UTF8Encoding $false
        $json = ($outCatalog | ConvertTo-Json -Depth 6) + "`n"
        [System.IO.File]::WriteAllText($localReleases, $json, $utf8NoBom)

        Write-Host "Uploading $FloraApkChannelReleasesJson ($($merged.Count) release(s)) ..."
        & scp @sshBase $localReleases "${remoteTarget}:${remoteReleasesPath}"
        if ($LASTEXITCODE -ne 0) { throw "scp releases.json failed (exit $LASTEXITCODE)" }

        Write-Host "APK channel published: $FloraApkChannelBase/$canonicalFileName"
        Write-Host "0.12 sideload pointer: $FloraApkChannelBase/$legacyHashedFileName"
    }
    finally {
        Remove-Item -LiteralPath $tmpLocal -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if ($BroadcastUpdate) {
    Write-Host ""
    Write-Host "Broadcast app-update notification (production) ..."
    & (Join-Path $PSScriptRoot "broadcast_app_update.ps1") -Production -Confirm
}
