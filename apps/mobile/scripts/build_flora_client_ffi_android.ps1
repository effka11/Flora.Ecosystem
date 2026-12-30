$ErrorActionPreference = "Stop"

# Cross-builds the flora-client-ffi cdylib for every Android ABI the module packages and copies
# the result into modules/flora_client_ffi/android/src/main/jniLibs/<abi>/.
#
# The build enables `--features fcs2`: the mobile app needs the v2 command/event ABI, and a
# default-feature build has no v2 dispatch (the v2 commands and events are compiled only with
# that feature).
#
# Equivalent raw command per ABI (what cargo-ndk runs with the NDK linkers configured):
#   cargo build -p flora-client-ffi --release --features fcs2 --target aarch64-linux-android
#   cargo build -p flora-client-ffi --release --features fcs2 --target armv7-linux-androideabi
#   cargo build -p flora-client-ffi --release --features fcs2 --target x86_64-linux-android

$module = Join-Path $PSScriptRoot "../modules/flora_client_ffi"
$repo = (Resolve-Path (Join-Path $PSScriptRoot "../../..")).Path
$jniLibs = Join-Path $module "android/src/main/jniLibs"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "cargo is required: install Rust from https://rustup.rs"
}

# Mirrors cargo-ndk's own NDK discovery: explicit NDK env vars first, then the
# highest installed version under <sdk>\ndk for ANDROID_HOME/ANDROID_SDK_ROOT or
# the default %LOCALAPPDATA%\Android\Sdk location.
function Find-HighestNdk {
    param([string] $Root)
    if ([string]::IsNullOrWhiteSpace($Root) -or -not (Test-Path $Root)) {
        return $null
    }
    $best = $null
    foreach ($dir in Get-ChildItem -Path $Root -Directory -ErrorAction SilentlyContinue) {
        $version = $null
        if ([Version]::TryParse($dir.Name, [ref]$version)) {
            if (-not $best -or $version -gt $best.Version) {
                $best = [pscustomobject]@{ Version = $version; Path = $dir.FullName }
            }
        }
    }
    if ($best) { return $best.Path }
    return $null
}

$ndk = @(
    $env:ANDROID_NDK_HOME,
    $env:ANDROID_NDK_ROOT,
    $env:ANDROID_NDK_PATH,
    $env:NDK_HOME
) | Where-Object { $_ } | Select-Object -First 1
if ($ndk -and (Test-Path $ndk)) {
    $versionedNdk = Find-HighestNdk $ndk
    if ($versionedNdk) { $ndk = $versionedNdk }
}
if (-not $ndk) {
    $sdkRoots = @(
        $env:ANDROID_HOME,
        $env:ANDROID_SDK_ROOT,
        $env:ANDROID_SDK_HOME
    ) | Where-Object { $_ }
    if ($env:LOCALAPPDATA) {
        $sdkRoots += (Join-Path $env:LOCALAPPDATA "Android\Sdk")
    }
    foreach ($sdkRoot in $sdkRoots) {
        $ndk = Find-HighestNdk (Join-Path $sdkRoot "ndk")
        if ($ndk) { break }
    }
}
if (-not $ndk) {
    throw ("Android NDK not found: set ANDROID_NDK_HOME (or ANDROID_NDK_ROOT) to the NDK " +
        "directory, or install the NDK under `$env:LOCALAPPDATA\Android\Sdk\ndk. Install it " +
        "from the Android Studio SDK Manager or the command-line tools.")
}
if (-not (Test-Path $ndk)) {
    throw "Android NDK path does not exist: $ndk"
}
# Pin cargo-ndk to the exact NDK validated above.
$env:ANDROID_NDK_HOME = $ndk
Write-Host "Android NDK: $ndk"

if (-not (Get-Command cargo-ndk -ErrorAction SilentlyContinue)) {
    throw ("cargo-ndk is required: install it with 'cargo install cargo-ndk'. It invokes " +
        "'cargo build -p flora-client-ffi --release --target aarch64-linux-android' (plus the " +
        "armv7 and x86_64 targets) with the NDK linkers configured for this host.")
}

$targets = @(
    @{ Rust = "aarch64-linux-android"; Abi = "arm64-v8a" },
    @{ Rust = "armv7-linux-androideabi"; Abi = "armeabi-v7a" },
    @{ Rust = "x86_64-linux-android"; Abi = "x86_64" }
)

foreach ($target in $targets) {
    rustup target add $target.Rust | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "rustup target add $($target.Rust) failed; install the target and retry"
    }
}

Push-Location $repo
try {
    cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o $jniLibs build -p flora-client-ffi --release --features fcs2
    if ($LASTEXITCODE -ne 0) {
        throw "cargo ndk build -p flora-client-ffi failed with exit code $LASTEXITCODE"
    }
}
finally {
    Pop-Location
}

foreach ($target in $targets) {
    $so = Join-Path $jniLibs "$($target.Abi)/libflora_client_ffi.so"
    if (-not (Test-Path $so)) {
        throw ("Expected $so after the cross-build. Check that flora-client-ffi still declares " +
            "the cdylib crate type and that the target $($target.Rust) built.")
    }
}

Write-Host "flora-client-ffi Android libraries ready under $jniLibs (arm64-v8a, armeabi-v7a, x86_64)"
