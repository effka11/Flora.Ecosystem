# Валидатор границ Rust-workspace (next-architecture.md §2.3).
# Категории учитывают products/* (App Social + Functional) и backend/crates host.

param(
    [string]$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot ".."))
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$manifestPath = Join-Path $RepoRoot "Cargo.toml"
if (-not (Test-Path $manifestPath)) {
    Write-Error "Не найден $manifestPath"
    exit 1
}

$repoRoot = $RepoRoot
$metadataJson = cargo metadata --format-version 1 --no-deps --manifest-path $manifestPath
if ($LASTEXITCODE -ne 0) {
    Write-Error "cargo metadata завершился с ошибкой"
    exit 1
}
$metadata = $metadataJson | ConvertFrom-Json

$packages = @($metadata.packages)
$internalNames = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
foreach ($package in $packages) { [void]$internalNames.Add($package.name) }

# Social module root names (App product internals)
$socialModuleRoots = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
@(
    "flora-auth", "flora-users", "flora-content", "flora-messaging",
    "flora-chat-organizer", "flora-music", "flora-notifications", "flora-verification"
) | ForEach-Object { [void]$socialModuleRoots.Add($_) }

$functionalKernels = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
@(
    "fscp-core", "fscp-crypto", "fscp-contracts",
    "fira-core", "fira-contracts",
    "fsa-core", "fsa-contracts",
    "flora-economy-crypto", "flora-economy-contracts",
    "flora-economy-wasm", "flora-economy-witness",
    "flora-governance-crypto", "flora-governance-contracts",
    "fpp-crypto", "fpp-contracts", "fpp-core",
    "frc-i", "frc-i-integration", "frc-i-wasm", "frc-i-mobile-ffi",
    "frc-a-core", "frc-a-cli", "frc-a-polygon", "frc-v", "frc-v-cli", "frc-v-polygon", "frc-v-wasm", "flora-codec-tools"
) | ForEach-Object { [void]$functionalKernels.Add($_) }

function Get-CrateCategory {
    param($Package)

    $name = $Package.name
    $manifestDir = Split-Path -Parent $Package.manifest_path
    $relative = [System.IO.Path]::GetRelativePath($repoRoot, $manifestDir).Replace("\", "/")

    if ($relative -eq "backend/crates/flora-api") { return "api" }
    if ($relative -eq "backend/crates/flora-shared") { return "shared" }
    if ($relative -eq "backend/crates/flora-migrate") { return "migrate" }
    if ($relative -eq "backend/Tests/parity") { return "parity" }
    if ($relative.StartsWith("backend/crates/infrastructure/")) { return "infrastructure" }

    if ($relative -eq "products/Flora.Social/crates/flora-social") { return "product" }
    if ($relative.StartsWith("products/Flora.Social/crates/modules/")) {
        if ($name.EndsWith("-contracts")) { return "module-contracts" }
        return "module-root"
    }

    # Target rev 15: functional client product (Flora.Client).
    if ($relative.StartsWith("products/Flora.Client/")) {
        if ($name.EndsWith("-contracts")) { return "functional-contracts" }
        return "functional-client"
    }

    # Target rev 15: host-neutral libs and app-side host adapters.
    if ($relative.StartsWith("libs/")) { return "libs" }
    if ($relative.StartsWith("apps/_shared/")) { return "apps-shared" }
    if ($relative.StartsWith("apps/")) { return "apps-host" }

    if ($relative.StartsWith("products/FSCP/") -or
        $relative.StartsWith("products/FIRA/") -or
        $relative.StartsWith("products/FSA/") -or
        $relative.StartsWith("products/FEP/") -or
        $relative.StartsWith("products/FGP/") -or
        $relative.StartsWith("products/FPP/") -or
        $relative.StartsWith("products/FRC/")) {
        if ($name -eq "flora-economy") { return "functional-runtime" }
        if ($name.EndsWith("-contracts")) { return "functional-contracts" }
        if ($name.EndsWith("-crypto") -or $name -eq "fscp-core" -or $name -eq "fira-core" -or
            $name -eq "fsa-core" -or
            $name.StartsWith("frc-") -or $name -eq "flora-codec-tools") {
            return "functional-kernel"
        }
        return "functional-kernel"
    }

    return "unknown"
}

# Target rev 20.2: per-crate adjacency for Flora.Client (next-architecture.md §8.1).
# Broad `flora-client*` matching is not enough: core must not gain FSCP, state must stay external-only,
# request-building must be shared rather than duplicated in I/O adapters, and the Mobile UI bridge
# (`flora-client-host`) must stay contract-only (no FSCP/state/secrets).
$floraClientAdjacency = @{
    "flora-client-api-contracts"    = @()
    "flora-client-bridge-contracts" = @()
    "flora-client-request"         = @("flora-client-api-contracts")
    "flora-client-state"        = @()
    "flora-client-fscp-state"   = @("flora-client-state", "fscp-client")
    "flora-client"              = @("flora-client-api-contracts", "flora-client-request", "flora-client-state")
    "flora-client-chat"         = @("flora-client", "fscp-client", "flora-client-state", "flora-client-fscp-state")
    "flora-client-web"          = @(
        "flora-client", "flora-client-request", "fscp-client", "fscp-crypto", "flora-client-state",
        "flora-client-fscp-state", "flora-client-chat",
        "flora-economy-wasm", "fpp-core", "frc-i-wasm"
    )
    "flora-client-http"         = @("flora-client-request", "flora-client-api-contracts")
    "flora-client-native"       = @("flora-client", "flora-economy-crypto", "fpp-core", "frc-i")
    "flora-client-host"         = @("flora-client-api-contracts", "flora-client-bridge-contracts")
    "flora-client-ffi"          = @("flora-client-native", "flora-client-chat", "flora-client-state", "flora-client-fscp-state", "flora-client-bridge-contracts")
}

$errors = [System.Collections.Generic.List[string]]::new()

foreach ($package in $packages) {
    $category = Get-CrateCategory -Package $package
    if ($category -eq "unknown") {
        $errors.Add("[$($package.name)] не классифицирован — обновите validate-architecture-rust.ps1 / next-architecture.md §2.3.")
        continue
    }
    if ($category -eq "parity") { continue }

    $internalDeps = @($package.dependencies | Where-Object {
            $internalNames.Contains($_.name) -and
            (-not $_.kind -or $_.kind -eq "normal")
        })

    foreach ($dependency in $internalDeps) {
        $dep = $dependency.name
        $allowed = switch ($category) {
            "api" { ($dep -eq "flora-social") -or ($dep -eq "flora-shared") }
            "product" {
                # Composition: module roots + their contracts (ports) + shared + functional.
                $socialModuleRoots.Contains($dep) -or ($dep -eq "flora-shared") -or
                ($dep -eq "flora-economy") -or $functionalKernels.Contains($dep) -or
                ($dep.StartsWith("flora-") -and $dep.EndsWith("-contracts"))
            }
            "module-root" {
                $dep.EndsWith("-contracts") -or ($dep -eq "flora-shared") -or
                ($dep -eq "$($package.name)-crypto") -or
                $functionalKernels.Contains($dep) -or ($dep -eq "fira-core") -or ($dep -eq "fscp-core")
            }
            "module-contracts" { $dep -eq "flora-shared" }
            "shared" { $false }
            "migrate" { $socialModuleRoots.Contains($dep) -or ($dep -eq "flora-shared") -or ($dep -eq "flora-economy") }
            "infrastructure" { $dep.EndsWith("-contracts") -or ($dep -eq "flora-shared") }
            "functional-kernel" {
                # Portable: only other functional crates + flora-shared for FIRA parity primitives.
                $functionalKernels.Contains($dep) -or ($dep -eq "flora-shared") -or
                $dep.EndsWith("-contracts")
            }
            "functional-contracts" {
                $dep.EndsWith("-contracts") -or ($dep -eq "flora-shared") -or $functionalKernels.Contains($dep)
            }
            "functional-runtime" {
                $dep.EndsWith("-contracts") -or ($dep -eq "flora-shared") -or
                ($dep -eq "$($package.name)-crypto") -or $functionalKernels.Contains($dep)
            }
            "functional-client" {
                # Flora.Client: own crates + FSCP kernel/chat + adapter kernels only.
                $dep.StartsWith("flora-client") -or ($dep -eq "fscp-client") -or ($dep -eq "fscp-crypto") -or
                $functionalKernels.Contains($dep)
            }
            "libs" {
                # Host-neutral: external + libs contracts only.
                ($dep -eq "view-id") -or ($dep -eq "flora-ui-contracts") -or
                ($dep -eq "render-contracts") -or ($dep -eq "fgui") -or ($dep -eq "fgt")
            }
            "apps-shared" {
                # Host adapters: libs + product contracts/kernels + transport adapter.
                ($dep -eq "view-id") -or ($dep -eq "flora-ui-contracts") -or
                ($dep -eq "render-contracts") -or ($dep -eq "fgui") -or ($dep -eq "fgt") -or
                ($dep -eq "ui-driver") -or ($dep -eq "fgce-adapter") -or
                ($dep -eq "text-adapter") -or ($dep -eq "canvas-ui") -or
                ($dep -eq "flora-client-http") -or ($dep -eq "flora-tokens") -or
                $dep.EndsWith("-contracts") -or $functionalKernels.Contains($dep)
            }
            "apps-host" {
                # App views/shells/wasm-entry: libs + contracts/kernels + host adapters.
                ($dep -eq "flora-ui") -or ($dep -eq "flora-tokens") -or
                ($dep -eq "view-id") -or ($dep -eq "flora-ui-contracts") -or
                ($dep -eq "render-contracts") -or ($dep -eq "fgui") -or ($dep -eq "fgt") -or
                ($dep -eq "ui-driver") -or ($dep -eq "fgce-adapter") -or
                ($dep -eq "text-adapter") -or ($dep -eq "canvas-ui") -or
                ($dep -eq "flora-client-http") -or ($dep -eq "flora-client-web") -or
                $dep.EndsWith("-contracts") -or $functionalKernels.Contains($dep)
            }
        }
        # Hard ban: functional must never depend on Social modules / flora-social
        if ($category.StartsWith("functional") -and (
                $socialModuleRoots.Contains($dep) -or ($dep -eq "flora-social"))) {
            $allowed = $false
        }
        if (-not $allowed) {
            $errors.Add("[$($package.name)] ($category) недопустимая зависимость -> [$dep]. Правила: next-architecture.md §2.3.")
        }
    }

    if ($floraClientAdjacency.ContainsKey($package.name)) {
        $allowedClientDeps = $floraClientAdjacency[$package.name]
        foreach ($dependency in $internalDeps) {
            if (-not ($allowedClientDeps -contains $dependency.name)) {
                $errors.Add("[$($package.name)] Flora.Client adjacency violation -> [$($dependency.name)]. Разрешено: next-architecture.md §8.1.")
            }
        }
    }
}

if ($errors.Count -gt 0) {
    $errors | ForEach-Object { Write-Error $_ }
    exit 1
}

Write-Host "Rust architecture validation passed ($($packages.Count) crates)."
