//! Граница `flora-api` для DPoP-гейта (P7-1).
//!
//! DPoP-поверхность приходит хосту через композицию продукта (`flora_social`):
//! порт и DTO принадлежат contracts-крейту модуля Auth, реализация — самому
//! модулю, но хост импортирует их только из product-крейта
//! (`tools/architecture.toml`: `api` → `product`/`shared`/`libs`).
//!
//! Проверка статическая — по исходникам и манифесту `backend/crates/flora_api`, —
//! потому что правило архитектуры держится на импортах, а не на рантайм-поведении.

use std::path::{Path, PathBuf};

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_sources(dir: &Path, sources: &mut Vec<(PathBuf, String)>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_sources(&path, sources);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            sources.push((path, text));
        }
    }
}

fn sources(include_tests: bool) -> Vec<(PathBuf, String)> {
    let root = crate_dir();
    let mut found = Vec::new();
    rust_sources(&root.join("src"), &mut found);
    if include_tests {
        rust_sources(&root.join("tests"), &mut found);
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!found.is_empty(), "исходники flora-api не найдены");
    found
}

fn relative(path: &Path) -> String {
    path.strip_prefix(crate_dir())
        .map(|rest| rest.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.display().to_string())
}

/// Строки кода без комментариев и строковых литералов: `//`-хвост и текст в `"…"`
/// отбрасываются, поэтому упоминание крейта в документации или лог-метке не
/// считается импортом.
fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(|line| {
        let without_literals = match line.find('"') {
            Some(first) => &line[..first],
            None => line,
        };
        without_literals.split("//").next().unwrap_or_default()
    })
}

/// Операторы `use` целиком (в т.ч. многострочные `use x::{ ... };`).
fn use_statements(text: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current: Option<String> = None;
    for line in code_lines(text) {
        let trimmed = line.trim();
        match current.as_mut() {
            Some(statement) => {
                statement.push(' ');
                statement.push_str(trimmed);
                if trimmed.ends_with(';') {
                    statements.push(current.take().unwrap_or_default());
                }
            }
            None => {
                if trimmed.starts_with("use ") || trimmed.starts_with("pub use ") {
                    if trimmed.ends_with(';') {
                        statements.push(trimmed.to_string());
                    } else {
                        current = Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    if let Some(statement) = current {
        statements.push(statement);
    }
    statements
}

/// Имя крейта модуля Auth в коде (крейты пишутся через `_`, в прозе — через `-`).
/// Собирается из частей, чтобы сам файл проверки не содержал строки-триггера.
const AUTH_CRATE_PREFIX: &str = concat!("flora", "_", "auth");

#[test]
fn host_never_imports_the_auth_module_crates_directly() {
    for (path, text) in sources(true) {
        let name = relative(&path);
        for statement in use_statements(&text) {
            assert!(
                !statement.contains(AUTH_CRATE_PREFIX),
                "{name}: DPoP-поверхность берётся только из `flora_social` \
                 (композиция продукта), прямой импорт крейтов модуля Auth запрещён: {statement}"
            );
        }
        for line in code_lines(&text) {
            assert!(
                !line.contains(AUTH_CRATE_PREFIX),
                "{name}: прямое обращение к крейтам модуля Auth запрещено: {line}"
            );
        }
    }
}

#[test]
fn manifest_does_not_depend_on_the_auth_module_crates() {
    let manifest = std::fs::read_to_string(crate_dir().join("Cargo.toml")).expect("Cargo.toml");
    let forbidden_dependency = concat!("flora", "-", "auth");
    for line in manifest.lines() {
        let code = line.split('#').next().unwrap_or_default().trim();
        assert!(
            !code.contains(forbidden_dependency),
            "flora-api не должен зависеть от крейтов модуля Auth напрямую: {code}"
        );
    }
    assert!(
        manifest.contains("flora-social"),
        "DPoP-поверхность приходит через product-крейт `flora-social`"
    );
}

#[test]
fn dpop_surface_is_imported_from_the_product_composition() {
    let dpop =
        std::fs::read_to_string(crate_dir().join("src").join("dpop.rs")).expect("src/dpop.rs");
    let statement = use_statements(&dpop)
        .into_iter()
        .find(|statement| statement.contains("flora_social::"))
        .expect("DPoP-гейт обязан импортировать поверхность из `flora_social`");
    for required in [
        "DpopVerifier",
        "DpopProofVerifier",
        "DpopProofRequest",
        "DpopVerificationError",
        "DpopEnforcement",
        "VerifiedDpopJkt",
        "DPOP_PROOF_HEADER",
        "DPOP_AUTHORIZATION_SCHEME",
        "AccessTokenBindingResolver",
        "AccessTokenDpopBinding",
        "access_token_binding_resolver",
    ] {
        assert!(
            statement.contains(required),
            "в импорте из `flora_social` нет {required}: {statement}"
        );
    }
}

#[test]
fn host_never_touches_the_database() {
    for (path, text) in sources(false) {
        for line in code_lines(&text) {
            for needle in ["sqlx", "PgPool", "postgres"] {
                assert!(
                    !line.contains(needle),
                    "{} не должен ссылаться на БД ({needle}): доступ к данным — только у \
                     модуля-владельца",
                    relative(&path)
                );
            }
        }
    }
}

#[test]
fn host_does_not_import_other_module_internals() {
    for (path, text) in sources(false) {
        for line in code_lines(&text) {
            for forbidden in [
                "flora_messaging",
                "flora_notifications",
                "flora_content",
                "flora_users",
                "flora_music",
                "fscp_",
                "flora_client",
            ] {
                assert!(
                    !line.contains(forbidden),
                    "{} импортирует чужой модуль: {forbidden}",
                    relative(&path)
                );
            }
        }
    }
}
