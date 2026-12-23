#Requires -Version 5.1
<#
  Retired (Phase 5): EF migrations and Flora.Migrations were removed with the C# host.
  Use flora-migrate (backend/crates/flora_migrate) for schema evolution.
#>
Write-Error "apply_flora_migrations.ps1 retired - C# / EF removed. Use: cargo run -p flora-migrate -- --help"
exit 1
