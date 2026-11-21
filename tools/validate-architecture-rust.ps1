# Валидатор границ Rust-workspace.
#
# Единственный источник правил — `tools/architecture.toml` (схема — `tools/architecture.schema.md`).
# Скрипт не содержит категорий, adjacency или запретов: он читает TOML (через python3/python +
# `tomllib`, Python 3.11+, без новых зависимостей) и сверяет его с рабочим деревом из
# `cargo metadata --format-version 1 --no-deps`.
#
# Семантика правил, которую скрипт добавляет к данным:
#   * `own-crypto` в `[allowed_edges]` — собственный крейт `<package.name>-crypto`;
#   * Functional-продукты не зависят от Flora.Social (architecture.md §2.3) — жёсткий запрет
#     поверх `[[edge_ban]]`, действует и при неполной таблице запретов.
#
# Использование:
#   pwsh ./tools/validate-architecture-rust.ps1            # проверка дерева
#   pwsh ./tools/validate-architecture-rust.ps1 -SelfTest  # inline fixtures, без cargo и без записи

param(
    [string]$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")),
    [switch]$SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$RegistryRelativePath = "tools/architecture.toml"

# --- Семантика схемы (не данные о крейтах) ----------------------------------
$OwnCryptoSentinel = "own-crypto"
$FunctionalCategoryPrefix = "functional"
$FunctionalForbiddenTargetCategories = @("module-root", "product")
$SocialCompositionCrate = "flora-social"

function ConvertTo-RegistryPath {
    param([string]$Path)

    $normalized = ([string]$Path).Replace("\", "/")
    while ($normalized.StartsWith("./")) {
        $normalized = $normalized.Substring(2)
    }
    return $normalized.TrimEnd("/")
}

function Get-OptionalStringArray {
    param($Table, [string]$Field)

    $property = $Table.PSObject.Properties[$Field]
    if (-not $property) { return @() }
    return @($property.Value | ForEach-Object { [string]$_ })
}

function ConvertFrom-TomlRegistry {
    param([string]$Path)

    if (-not (Test-Path -LiteralPath $Path)) {
        throw "Не найден $Path — правила читаются только из $RegistryRelativePath."
    }

    $converter = 'import tomllib,json,sys; print(json.dumps(tomllib.load(open(sys.argv[1],"rb"))))'
    $attempts = [System.Collections.Generic.List[string]]::new()
    foreach ($candidate in @("python3", "python")) {
        $command = Get-Command $candidate -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $command) { continue }

        $output = & $command.Source -c $converter $Path 2>&1
        if ($LASTEXITCODE -eq 0) {
            $jsonText = (@($output) | Where-Object { $_ -is [string] }) -join ""
            return ($jsonText | ConvertFrom-Json)
        }
        $attempts.Add("$($command.Source): $((@($output) | ForEach-Object { [string]$_ }) -join ' ')")
    }

    $message = @(
        "Не удалось прочитать ${RegistryRelativePath}: нужен Python 3.11+ с модулем tomllib (команда python3 или python).",
        'Проверка: python3 -c "import tomllib"',
        "Установка: https://www.python.org/downloads/",
        "Попытки:"
    ) + @($attempts)
    throw ($message -join [Environment]::NewLine)
}

function New-RegistryModel {
    param($Registry)

    $errors = [System.Collections.Generic.List[string]]::new()
    $rows = [System.Collections.Generic.List[object]]::new()
    $byName = [System.Collections.Generic.Dictionary[string, object]]::new([StringComparer]::Ordinal)
    $seenPaths = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)

    foreach ($crate in @($Registry.crate)) {
        $name = [string]$crate.name
        $path = ConvertTo-RegistryPath ([string]$crate.path)
        if ($byName.ContainsKey($name)) {
            $errors.Add("tools/architecture.toml: крейт '$name' зарегистрирован больше одного раза.")
            continue
        }
        if (-not $seenPaths.Add($path)) {
            $errors.Add("tools/architecture.toml: путь '$path' зарегистрирован больше одного раза.")
        }
        $row = [pscustomobject]@{
            Name     = $name
            Path     = $path
            Category = [string]$crate.category
            Status   = [string]$crate.status
        }
        $byName[$name] = $row
        $rows.Add($row)
    }

    $allowedEdges = [System.Collections.Generic.Dictionary[string, object]]::new([StringComparer]::Ordinal)
    $allowedEdgesProperty = $Registry.PSObject.Properties['allowed_edges']
    if ($allowedEdgesProperty) {
        foreach ($category in $allowedEdgesProperty.Value.PSObject.Properties) {
            $targets = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
            foreach ($target in @($category.Value)) { [void]$targets.Add([string]$target) }
            $allowedEdges[$category.Name] = $targets
        }
    }

    $bans = [System.Collections.Generic.List[object]]::new()
    $bansProperty = $Registry.PSObject.Properties['edge_ban']
    if ($bansProperty) {
        foreach ($ban in @($bansProperty.Value)) {
            $bans.Add([pscustomobject]@{
                    FromCategories = @(Get-OptionalStringArray -Table $ban -Field "from_categories")
                    ToCategories   = @(Get-OptionalStringArray -Table $ban -Field "to_categories")
                    ToCrates       = @(Get-OptionalStringArray -Table $ban -Field "to_crates")
                    Reason         = [string]$ban.reason
                })
        }
    }

    $adjacency = [System.Collections.Generic.Dictionary[string, object]]::new([StringComparer]::Ordinal)
    $adjacencyProperty = $Registry.PSObject.Properties['flora_client_adjacency']
    if ($adjacencyProperty) {
        $cratesProperty = $adjacencyProperty.Value.PSObject.Properties['crates']
        if ($cratesProperty) {
            foreach ($crate in $cratesProperty.Value.PSObject.Properties) {
                $allowed = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
                foreach ($dependency in @($crate.Value)) { [void]$allowed.Add([string]$dependency) }
                $adjacency[$crate.Name] = $allowed
            }
        }
    }

    $forbidden = [System.Collections.Generic.List[object]]::new()
    $forbiddenProperty = $Registry.PSObject.Properties['forbidden_crates']
    if ($forbiddenProperty) {
        foreach ($entry in @($forbiddenProperty.Value)) {
            $forbidden.Add([pscustomobject]@{
                    Path     = ConvertTo-RegistryPath ([string]$entry.path)
                    Reason   = [string]$entry.reason
                    Decision = [string]$entry.decision
                })
        }
    }

    return [pscustomobject]@{
        CrateRows    = $rows
        ByName       = $byName
        AllowedEdges = $allowedEdges
        Bans         = $bans
        Adjacency    = $adjacency
        Forbidden    = $forbidden
        Errors       = $errors
    }
}

function Resolve-CrateCategory {
    param($Model, [string]$Name, [string]$RelativePath)

    $path = ConvertTo-RegistryPath $RelativePath
    if ($Model.ByName.ContainsKey($Name)) {
        $row = $Model.ByName[$Name]
        if ($row.Path -eq $path) { return $row.Category }
    }

    # Fallback: самый длинный зарегистрированный путь-префикс. Покрывает крейты внутри
    # уже зарегистрированных каталогов, включая `apps/_shared/{server,ui}` и вложенные крейты.
    $match = $null
    foreach ($row in $Model.CrateRows) {
        if ($path -eq $row.Path -or $path.StartsWith($row.Path + "/", [StringComparison]::Ordinal)) {
            if (-not $match -or $row.Path.Length -gt $match.Path.Length) { $match = $row }
        }
    }
    if ($match) { return $match.Category }
    return $null
}

function Get-WorkspacePackages {
    param([string]$RepoRoot)

    $manifestPath = Join-Path $RepoRoot "Cargo.toml"
    if (-not (Test-Path -LiteralPath $manifestPath)) {
        throw "Не найден $manifestPath"
    }

    $metadataJson = cargo metadata --format-version 1 --no-deps --manifest-path $manifestPath
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata завершился с ошибкой"
    }
    $metadata = $metadataJson | ConvertFrom-Json

    $internalNames = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($package in @($metadata.packages)) { [void]$internalNames.Add([string]$package.name) }

    $packages = [System.Collections.Generic.List[object]]::new()
    foreach ($package in @($metadata.packages)) {
        $manifestDir = Split-Path -Parent ([string]$package.manifest_path)
        $relativePath = ConvertTo-RegistryPath ([System.IO.Path]::GetRelativePath($RepoRoot, $manifestDir))

        $allDependencies = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        $dependencies = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        foreach ($dependency in @($package.dependencies)) {
            $kindProperty = $dependency.PSObject.Properties['kind']
            $kind = if ($kindProperty) { $kindProperty.Value } else { $null }
            if ($kind -and $kind -ne "normal") { continue }
            [void]$allDependencies.Add([string]$dependency.name)
            if (-not $internalNames.Contains([string]$dependency.name)) { continue }
            [void]$dependencies.Add([string]$dependency.name)
        }

        $packages.Add([pscustomobject]@{
                Name            = [string]$package.name
                Path            = $relativePath
                Dependencies    = @($dependencies | Sort-Object)
                AllDependencies = @($allDependencies | Sort-Object)
            })
    }
    return $packages
}

function Test-RegistryCoverage {
    param($Model, $Packages)

    $errors = [System.Collections.Generic.List[string]]::new()
    $workspaceNames = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($package in $Packages) { [void]$workspaceNames.Add($package.Name) }

    foreach ($package in $Packages) {
        if (-not $Model.ByName.ContainsKey($package.Name)) {
            $hint = Resolve-CrateCategory -Model $Model -Name $package.Name -RelativePath $package.Path
            $hintText = if ($hint) { " Путь попадает в категорию '$hint'." } else { "" }
            $errors.Add("[$($package.Name)] ($($package.Path)) отсутствует в tools/architecture.toml [[crate]].$hintText")
            continue
        }
        $row = $Model.ByName[$package.Name]
        if ($row.Status -ne "existing") {
            $errors.Add("[$($package.Name)] зарегистрирован как '$($row.Status)', но пакет есть в workspace. Tools: tools/architecture.toml.")
        }
        if ($row.Path -ne $package.Path) {
            $errors.Add("[[crate]] '$($package.Name)': path '$($row.Path)' не совпадает с manifest path '$($package.Path)'.")
        }
    }

    foreach ($row in $Model.CrateRows) {
        if ($row.Status -ne "existing") { continue }
        if (-not $workspaceNames.Contains($row.Name)) {
            $errors.Add("[[crate]] '$($row.Name)' (existing) отсутствует в workspace: ожидался $($row.Path).")
        }
    }

    return $errors
}

function Test-PackageEdges {
    param($Model, $Packages)

    $errors = [System.Collections.Generic.List[string]]::new()

    foreach ($package in $Packages) {
        $row = $null
        if ($Model.ByName.ContainsKey($package.Name)) { $row = $Model.ByName[$package.Name] }
        $category = if ($row) { $row.Category } else { Resolve-CrateCategory -Model $Model -Name $package.Name -RelativePath $package.Path }

        if (-not $category) {
            $errors.Add("[$($package.Name)] не классифицирован — добавьте [[crate]] в tools/architecture.toml.")
            continue
        }
        if (-not $Model.AllowedEdges.ContainsKey($category)) {
            $errors.Add("[$($package.Name)] категория '$category' отсутствует в [allowed_edges] tools/architecture.toml.")
            continue
        }

        $allowedTargets = $Model.AllowedEdges[$category]
        $ownCryptoName = "$($package.Name)-crypto"

        foreach ($dependency in $package.Dependencies) {
            if (-not $Model.ByName.ContainsKey($dependency)) { continue }
            $dependencyCategory = $Model.ByName[$dependency].Category

            $allowed = $allowedTargets.Contains($dependencyCategory)
            if (-not $allowed -and $dependency -eq $ownCryptoName -and $allowedTargets.Contains($OwnCryptoSentinel)) {
                $allowed = $true
            }
            if (-not $allowed) {
                $errors.Add("[$($package.Name)] ($category) недопустимая зависимость -> [$dependency] ($dependencyCategory). Правила: tools/architecture.toml [allowed_edges].")
            }

            foreach ($ban in $Model.Bans) {
                if ($ban.FromCategories -notcontains $category) { continue }
                if ($ban.ToCategories -contains $dependencyCategory -or $ban.ToCrates -contains $dependency) {
                    $errors.Add("[$($package.Name)] ($category) запрещённая зависимость -> [$dependency] ($dependencyCategory) [edge_ban]: $($ban.Reason).")
                }
            }

            if ($category.StartsWith($FunctionalCategoryPrefix, [StringComparison]::Ordinal) -and
                ($FunctionalForbiddenTargetCategories -contains $dependencyCategory -or $dependency -eq $SocialCompositionCrate)) {
                $errors.Add("[$($package.Name)] ($category) недопустимая зависимость -> [$dependency] ($dependencyCategory). Functional-продукты не зависят от Flora.Social (architecture.md §2.3).")
            }
        }

        if ($Model.Adjacency.ContainsKey($package.Name)) {
            $allowedAdjacent = $Model.Adjacency[$package.Name]
            foreach ($dependency in $package.Dependencies) {
                if (-not $allowedAdjacent.Contains($dependency)) {
                    $errors.Add("[$($package.Name)] Flora.Client adjacency violation -> [$dependency]. Разрешено: tools/architecture.toml [flora_client_adjacency] (next-architecture.md §8.1).")
                }
            }
        }

        # `[[edge_ban]].to_crates` also covers external dependencies (second UI
        # framework crates are external). Internal dependencies were checked above.
        if ($package.PSObject.Properties['AllDependencies']) {
            foreach ($dependency in $package.AllDependencies) {
                if ($Model.ByName.ContainsKey($dependency)) { continue }
                foreach ($ban in $Model.Bans) {
                    if ($ban.FromCategories -notcontains $category) { continue }
                    if ($ban.ToCrates -contains $dependency) {
                        $errors.Add("[$($package.Name)] ($category) запрещённая зависимость -> [$dependency] [edge_ban]: $($ban.Reason).")
                    }
                }
            }
        }
    }

    return $errors
}

function Test-ForbiddenCrates {
    param($Model, $Packages)

    $errors = [System.Collections.Generic.List[string]]::new()
    foreach ($package in $Packages) {
        foreach ($forbidden in $Model.Forbidden) {
            $isExact = $package.Path.Equals($forbidden.Path, [StringComparison]::OrdinalIgnoreCase)
            $isNested = $package.Path.StartsWith($forbidden.Path + "/", [StringComparison]::OrdinalIgnoreCase)
            if ($isExact -or $isNested) {
                $errors.Add("[$($package.Name)] ($($package.Path)) — запрещённый путь крейта [forbidden_crates] '$($forbidden.Path)': $($forbidden.Reason); decision $($forbidden.Decision).")
            }
        }
    }
    return $errors
}

# --- Self-test --------------------------------------------------------------

$script:selfTestChecks = 0
$script:selfTestFailures = [System.Collections.Generic.List[string]]::new()

function Assert-SelfTest {
    param([string]$Description, [bool]$Condition, [string]$Detail = "")

    $script:selfTestChecks++
    if (-not $Condition) {
        $script:selfTestFailures.Add("self-test FAILED: $Description$([Environment]::NewLine)  $Detail")
    }
}

function New-SelfTestPackage {
    param([string]$Name, [string]$Path, [string[]]$Dependencies = @(), [string[]]$ExternalDependencies = @())

    return [pscustomobject]@{
        Name            = $Name
        Path            = ConvertTo-RegistryPath $Path
        Dependencies    = @($Dependencies)
        AllDependencies = @($Dependencies + $ExternalDependencies)
    }
}

function Add-RegistryFixtureRow {
    param($Model, [string]$Name, [string]$Path, [string]$Category, [string]$Status = "planned")

    $row = [pscustomobject]@{
        Name     = $Name
        Path     = ConvertTo-RegistryPath $Path
        Category = $Category
        Status   = $Status
    }
    $Model.CrateRows.Add($row)
    if (-not $Model.ByName.ContainsKey($Name)) { $Model.ByName[$Name] = $row }
}

function Invoke-ValidatorSelfTest {
    param($Model)

    # Крейты, которые появятся в P4, — только fixtures, репозиторий не меняется.
    Add-RegistryFixtureRow -Model $Model -Name "apps-shared-server" -Path "apps/_shared/server" -Category "apps-shared"
    Add-RegistryFixtureRow -Model $Model -Name "apps-shared-ui" -Path "apps/_shared/ui" -Category "apps-shared"
    Add-RegistryFixtureRow -Model $Model -Name "flora-client" -Path "products/flora-client/crates/flora-client" -Category "functional-client"
    Add-RegistryFixtureRow -Model $Model -Name "flora-client-http" -Path "products/flora-client/crates/flora-client-http" -Category "functional-client"

    $serversCategory = Resolve-CrateCategory -Model $Model -Name "apps-shared-server" -RelativePath "apps/_shared/server"
    Assert-SelfTest "пакет в apps/_shared/server классифицируется как apps-shared" ($serversCategory -eq "apps-shared") "получено: '$serversCategory'"

    $uiCategory = Resolve-CrateCategory -Model $Model -Name "apps-shared-ui" -RelativePath "apps/_shared/ui"
    Assert-SelfTest "пакет в apps/_shared/ui классифицируется как apps-shared" ($uiCategory -eq "apps-shared") "получено: '$uiCategory'"

    $nestedCategory = Resolve-CrateCategory -Model $Model -Name "apps-shared-server-shell" -RelativePath "apps/_shared/server/crates/shell"
    Assert-SelfTest "вложенный крейт в apps/_shared/server получает apps-shared по префиксу" ($nestedCategory -eq "apps-shared") "получено: '$nestedCategory'"

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "apps-shared-server" -Path "apps/_shared/server" -Dependencies @("flora-client-http"))
        ))
    Assert-SelfTest "apps-shared -> functional-client разрешён" ($errors.Count -eq 0) ($errors -join "; ")

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "social-web-server" -Path "apps/social-web/server" -Dependencies @("flora-client-web"))
        ))
    Assert-SelfTest "apps-host -> functional-client разрешён" ($errors.Count -eq 0) ($errors -join "; ")

    $errors = @(Test-ForbiddenCrates -Model $Model -Packages @(
            (New-SelfTestPackage -Name "social-web-server" -Path "apps/social-web/server"),
            (New-SelfTestPackage -Name "apps-shared-ui" -Path "apps/_shared/ui")
        ))
    $hasDesktopRule = @($Model.Forbidden | Where-Object { $_.Path -eq "apps/social-desktop" }).Count -eq 1
    Assert-SelfTest "README-only apps/social-desktop не является crate-нарушением" ($hasDesktopRule -and $errors.Count -eq 0) "правило в registry: $hasDesktopRule; ошибки: $($errors -join '; ')"

    $errors = @(Test-ForbiddenCrates -Model $Model -Packages @(
            (New-SelfTestPackage -Name "social-desktop-app" -Path "apps/social-desktop")
        ))
    Assert-SelfTest "крейт под apps/social-desktop запрещён [forbidden_crates]" ($errors.Count -eq 1 -and $errors[0] -like "*forbidden_crates*") ($errors -join "; ")

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "fscp-core" -Path "products/FSCP/crates/fscp-core" -Dependencies @("flora-auth"))
        ))
    $edgeBanFired = @($errors | Where-Object { $_ -like "*edge_ban*" }).Count -gt 0
    Assert-SelfTest "functional-kernel -> module-root ловится [edge_ban]" ($edgeBanFired) ($errors -join "; ")

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "flora-content" -Path "products/Flora.Social/crates/modules/flora-content" -Dependencies @("social-web-server"))
        ))
    $edgeBanFired = @($errors | Where-Object { $_ -like "*edge_ban*" }).Count -gt 0
    Assert-SelfTest "module-root -> apps-host ловится [edge_ban]" ($edgeBanFired) ($errors -join "; ")

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "flora-client" -Path "products/flora-client/crates/flora-client" -Dependencies @("fscp-core"))
        ))
    Assert-SelfTest "flora-client -> fscp-core ловится adjacency" ($errors.Count -eq 1 -and $errors[0] -like "*adjacency*") ($errors -join "; ")

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "flora-client" -Path "products/flora-client/crates/flora-client" -Dependencies @("flora-client-request"))
        ))
    Assert-SelfTest "flora-client -> flora-client-request разрешён adjacency" ($errors.Count -eq 0) ($errors -join "; ")

    Add-RegistryFixtureRow -Model $Model -Name "apps-shared-ui-dioxus" -Path "apps/_shared/ui-dioxus" -Category "apps-shared"

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "apps-shared-ui-dioxus" -Path "apps/_shared/ui-dioxus" -Dependencies @("flora-ui") -ExternalDependencies @("dioxus"))
        ))
    $frameworkBanFired = @($errors | Where-Object { $_ -like "*edge_ban*" }).Count -gt 0
    Assert-SelfTest "второй UI framework-крейт (dioxus) отклоняется [edge_ban]" ($frameworkBanFired) ($errors -join "; ")

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "flora-ui" -Path "apps/_shared/ui" -Dependencies @("flora-tokens", "render-contracts", "view-id") -ExternalDependencies @("leptos"))
        ))
    Assert-SelfTest "leptos — единственный разрешённый UI substrate" ($errors.Count -eq 0) ($errors -join "; ")

    $errors = @(Test-PackageEdges -Model $Model -Packages @(
            (New-SelfTestPackage -Name "social-web-server" -Path "apps/social-web/server" -Dependencies @("flora-social"))
        ))
    $thinBinaryProduct = @($errors | Where-Object { $_ -like "*недопустимая зависимость*" }).Count -gt 0
    Assert-SelfTest "thin binary -> product ловится allowed_edges" ($thinBinaryProduct) ($errors -join "; ")

    if ($script:selfTestFailures.Count -gt 0) {
        foreach ($failure in $script:selfTestFailures) { [Console]::Error.WriteLine($failure) }
        [Console]::Error.WriteLine("validator self-test: $($script:selfTestFailures.Count) of $($script:selfTestChecks) checks failed")
        exit 1
    }

    Write-Host "validator self-test: $($script:selfTestChecks) checks passed"
}

# --- Entry point ------------------------------------------------------------

$repoRoot = [System.IO.Path]::GetFullPath([string]$RepoRoot)
$registry = ConvertFrom-TomlRegistry -Path (Join-Path $repoRoot $RegistryRelativePath)
$model = New-RegistryModel -Registry $registry

if ($SelfTest) {
    Invoke-ValidatorSelfTest -Model $model
    exit 0
}

$errors = [System.Collections.Generic.List[string]]::new()
foreach ($registryError in $model.Errors) { $errors.Add($registryError) }

$packages = Get-WorkspacePackages -RepoRoot $repoRoot
foreach ($coverageError in (Test-RegistryCoverage -Model $model -Packages $packages)) { $errors.Add([string]$coverageError) }
foreach ($edgeError in (Test-PackageEdges -Model $model -Packages $packages)) { $errors.Add([string]$edgeError) }
foreach ($forbiddenError in (Test-ForbiddenCrates -Model $model -Packages $packages)) { $errors.Add([string]$forbiddenError) }

if ($errors.Count -gt 0) {
    foreach ($message in $errors) { [Console]::Error.WriteLine($message) }
    exit 1
}

Write-Host "Rust architecture validation passed ($($packages.Count) crates)."
