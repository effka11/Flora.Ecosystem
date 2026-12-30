//! Порт `Flora.Shared` — низкоуровневые утилиты без бизнес-логики (agents.md).
//!
//! Паритет с C# доказывается golden-векторами `documents/test-vectors/backend-parity/`
//! (генерация из эталона: `scripts/generate_golden_vectors.ps1`).

pub mod config;
pub mod dotnet_time;
pub mod flora_uuid;
pub mod latin_identifiers;
pub mod list_window;
pub mod media_signing;
pub mod npgsql;
pub mod ordinal;
pub mod rate_limit;
pub mod time_fmt;
pub mod ttl_cache;
pub mod uuid_v5;
