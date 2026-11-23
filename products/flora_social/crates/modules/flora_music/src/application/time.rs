//! Wire-формат дат Music (ADR-24): RFC3339 с миллисекундами и `Z`.
//!
//! Форматирование — `flora_shared::time_fmt` (chrono-совместимые правила дробной части).
//! Ошибка формата возможна только вне представимого четырёхзначным годом диапазона;
//! домен Music (`now_utc()` и `timestamptz` БД) в него не попадает, поэтому
//! ответ не роняется, а сбой фиксируется в логе.

use time::OffsetDateTime;

/// `...T12:00:00.000Z` — формат `System.Text.Json` для UTC `DateTime`.
pub fn format_utc(dt: OffsetDateTime) -> String {
    flora_shared::time_fmt::format_utc_millis(dt).unwrap_or_else(|error| {
        tracing::error!(%error, "RFC3339-форматирование даты вне диапазона");
        String::new()
    })
}

pub fn format_utc_opt(dt: Option<OffsetDateTime>) -> Option<String> {
    dt.map(format_utc)
}
