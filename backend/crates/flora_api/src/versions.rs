//! `/version` — порт `Flora.API/FloraVersions.cs`: манифест `flora_versions.json`
//! + версия сборки + опциональный коммит из `FLORA_BUILD_COMMIT`.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Форма ответа `/version` — контракт зафиксирован фикстурой `api-version.json`.
/// null-поле `commit` сериализуется явно (§4.3 — без skip_serializing_if).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FloraVersionResponse {
    pub ecosystem: String,
    /// Ключи словаря — как в манифесте (DictionaryKeyPolicy в minimal API не применяется).
    pub products: serde_json::Map<String, serde_json::Value>,
    pub api: String,
    pub commit: Option<String>,
}

impl FloraVersionResponse {
    /// Сборка ответа. `manifest_path` — найденный `flora_versions.json` (канонический)
    /// или `version` в корне репозитория: underscore-токены (`0_16_0_alpha`, `frc_i`)
    /// нормализуются в контрактный semver и hyphen-ключи.
    pub fn build(manifest_path: Option<&Path>, build_commit: Option<&str>) -> Self {
        let (ecosystem, products) = manifest_path
            .and_then(read_manifest)
            .unwrap_or_else(|| ("unknown".to_string(), serde_json::Map::new()));

        let commit = build_commit
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(str::to_string);

        Self {
            ecosystem,
            products,
            // Версия бинаря; синхронизирована с version.ecosystem через sync_version.mjs
            // (маркер synced-from-VERSION в backend/Cargo.toml) — как MSBuild Version в C#.
            api: env!("CARGO_PKG_VERSION").to_string(),
            commit,
        }
    }

    /// Продакшен-вариант: поиск манифеста по стандартным местам + env.
    pub fn from_process_env() -> Self {
        let commit = std::env::var("FLORA_BUILD_COMMIT").ok();
        Self::build(locate_manifest().as_deref(), commit.as_deref())
    }
}

fn read_manifest(path: &Path) -> Option<(String, serde_json::Map<String, serde_json::Value>)> {
    let text = std::fs::read_to_string(path).ok()?;
    parse_manifest(&text)
}

fn parse_manifest(text: &str) -> Option<(String, serde_json::Map<String, serde_json::Value>)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let ecosystem = normalize_version_token(
        value
            .get("ecosystem")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown"),
    );
    let products = value
        .get("products")
        .and_then(|v| v.as_object())
        .map(|map| {
            map.iter()
                .filter_map(|(k, v)| {
                    let raw = v.as_str()?;
                    if raw.trim().is_empty() {
                        return None;
                    }
                    Some((
                        k.replace('_', "-"),
                        serde_json::Value::String(normalize_version_token(raw)),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Some((ecosystem, products))
}

/// `version` в корне хранит underscore-токены (`0_16_0_alpha`), зеркала —
/// канонический semver. Нормализуем оба варианта к контракту `/version`.
fn normalize_version_token(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut parts = trimmed.split('_');
    let (Some(major), Some(minor), Some(patch)) = (parts.next(), parts.next(), parts.next()) else {
        return trimmed.to_string();
    };
    if !is_ascii_digits(major) || !is_ascii_digits(minor) || !is_ascii_digits(patch) {
        return trimmed.to_string();
    }
    let rest: Vec<&str> = parts.collect();
    let base = format!("{major}.{minor}.{patch}");
    match rest.as_slice() {
        [] => base,
        [pre] if pre.chars().all(|c| c.is_ascii_alphanumeric()) => format!("{base}-{pre}"),
        _ => trimmed.to_string(),
    }
}

fn is_ascii_digits(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_digit())
}

/// Порядок поиска манифеста версий: `FLORA_VERSIONS_PATH` → рядом с бинарём →
/// текущий каталог → корневой `version` (dev-запуск из backend/ или из корня репо).
fn locate_manifest() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("FLORA_VERSIONS_PATH") {
        let p = PathBuf::from(explicit);
        return p.exists().then_some(p);
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("flora_versions.json"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("flora_versions.json"));
        candidates.push(cwd.join("version"));
        candidates.push(cwd.join("..").join("version"));
    }
    candidates.into_iter().find(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_manifest_falls_back_to_unknown_like_csharp() {
        let response = FloraVersionResponse::build(None, None);
        assert_eq!(response.ecosystem, "unknown");
        assert!(response.products.is_empty());
        assert_eq!(response.commit, None);
    }

    #[test]
    fn commit_is_trimmed_and_empty_becomes_null() {
        let with_commit = FloraVersionResponse::build(None, Some("  abc123  "));
        assert_eq!(with_commit.commit.as_deref(), Some("abc123"));
        let empty = FloraVersionResponse::build(None, Some("   "));
        assert_eq!(empty.commit, None);
    }

    #[test]
    fn null_commit_serializes_explicitly() {
        let json = serde_json::to_string(&FloraVersionResponse::build(None, None)).unwrap();
        assert!(
            json.contains("\"commit\":null"),
            "нет explicit null: {json}"
        );
    }

    #[test]
    fn underscore_manifest_tokens_normalize_to_contract_semver() {
        let (ecosystem, products) = parse_manifest(
            r#"{
                "ecosystem": "0_16_0_alpha",
                "products": {
                    "social": "0_16_0_alpha",
                    "frc_i": "0_7_0_alpha"
                }
            }"#,
        )
        .expect("manifest");
        assert_eq!(ecosystem, "0.16.0-alpha");
        assert_eq!(
            products.get("social").and_then(|v| v.as_str()),
            Some("0.16.0-alpha")
        );
        assert_eq!(
            products.get("frc-i").and_then(|v| v.as_str()),
            Some("0.7.0-alpha")
        );
        assert!(!products.contains_key("frc_i"));
    }

    #[test]
    fn canonical_manifest_is_unchanged() {
        let (ecosystem, products) =
            parse_manifest(r#"{"ecosystem":"0.16.0-alpha","products":{"frc-i":"0.7.0-alpha"}}"#)
                .expect("manifest");
        assert_eq!(ecosystem, "0.16.0-alpha");
        assert_eq!(
            products.get("frc-i").and_then(|v| v.as_str()),
            Some("0.7.0-alpha")
        );
    }

    #[test]
    fn normalize_version_token_handles_stable_and_prerelease() {
        assert_eq!(normalize_version_token("0_16_0_alpha"), "0.16.0-alpha");
        assert_eq!(normalize_version_token("0_1_0"), "0.1.0");
        assert_eq!(normalize_version_token("0.16.0-alpha"), "0.16.0-alpha");
        assert_eq!(normalize_version_token("0_16_alpha"), "0_16_alpha");
    }
}
