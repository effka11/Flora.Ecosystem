//! Формат дат как у System.Text.Json для UTC DateTime.

use time::OffsetDateTime;

/// RFC3339 UTC ровно с 3 знаками дроби (`…T12:00:00.000Z`) — паритет chrono `SecondsFormat::Millis`.
pub fn format_utc(dt: OffsetDateTime) -> Result<String, String> {
    flora_shared::time_fmt::format_utc_millis(dt).map_err(|e| e.to_string())
}
