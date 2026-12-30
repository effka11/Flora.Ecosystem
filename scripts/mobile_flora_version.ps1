function Read-FloraVersionManifest([string]$Root) {
    $versionPath = Join-Path $Root "version"
    if (-not (Test-Path -LiteralPath $versionPath)) {
        throw "Missing version at repo root: $versionPath"
    }
    return Get-Content -LiteralPath $versionPath -Raw | ConvertFrom-Json
}

# Repo root `version` stores underscore tokens (`0_16_0_alpha`); app manifests,
# APK names and update channels use canonical semver (`0.16.0-alpha`).
function ConvertTo-FloraSemver([string]$Raw) {
    $trimmed = if ($null -eq $Raw) { "" } else { $Raw.Trim() }
    $match = [regex]::Match($trimmed, '^(\d+)_(\d+)_(\d+)(?:_([0-9A-Za-z]+))?$')
    if (-not $match.Success) {
        return $trimmed
    }
    $semver = '{0}.{1}.{2}' -f $match.Groups[1].Value, $match.Groups[2].Value, $match.Groups[3].Value
    if ($match.Groups[4].Success) {
        return "$semver-$($match.Groups[4].Value)"
    }
    return $semver
}

function Get-FloraSocialVersion([string]$Root) {
    $manifest = Read-FloraVersionManifest $Root
    $version = $manifest.products.social
    if ([string]::IsNullOrWhiteSpace($version)) {
        throw "version.products.social must be a non-empty semver string"
    }
    return ConvertTo-FloraSemver ([string]$version)
}

function Get-FloraMobileVersion([string]$Root) {
    return Get-FloraSocialVersion $Root
}

function Get-FloraEcosystemVersion([string]$Root) {
    $manifest = Read-FloraVersionManifest $Root
    $version = $manifest.ecosystem
    if ([string]::IsNullOrWhiteSpace($version)) {
        throw "version.ecosystem must be a non-empty semver string"
    }
    return ConvertTo-FloraSemver ([string]$version)
}

function Get-FloraAndroidApkFileName([string]$Root) {
    $version = Get-FloraMobileVersion $Root
    return "flora-v$version.apk"
}

function Get-FloraAndroidSocialApkFileName([string]$Root) {
    $version = Get-FloraMobileVersion $Root
    $token = [regex]::Replace($version, '[^0-9A-Za-z]+', '_').Trim('_')
    return "flora_social_$token.apk"
}

function Get-FloraAndroidLegacyApkFileName([string]$Root, [string]$Sha8 = "") {
    $version = Get-FloraMobileVersion $Root
    if ($Sha8) {
        return "flora.social-v$version-android-$Sha8.apk"
    }
    return "flora.social-v$version-android.apk"
}

function Get-FloraAndroidDistApkPath([string]$MobileDir, [string]$Root) {
    Join-Path $MobileDir "dist\$(Get-FloraAndroidSocialApkFileName $Root)"
}
