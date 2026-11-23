//! chrono-совместимый RFC3339: форматирование и serde-адаптеры (ADR-24).
//!
//! Wire-формат дат заморожен: до миграции `chrono::DateTime<Utc>` писал RFC3339 с `Z`
//! и дробной частью группами 3/6/9 знаков **с** хвостовыми нулями (`...00.500Z`);
//! при нулевых наносекундах — без точки. Штатный `time::serde::rfc3339` обрезает
//! хвостовые нули, поэтому ширина выбирается здесь по правилу chrono `%.f`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use time::format_description::BorrowedFormatItem;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

const NO_FRACTION: &[BorrowedFormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]Z");
const MILLISECONDS: &[BorrowedFormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
const MICROSECONDS: &[BorrowedFormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:6]Z");
const NANOSECONDS: &[BorrowedFormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:9]Z");

fn format_with(
    value: OffsetDateTime,
    items: &[BorrowedFormatItem<'static>],
) -> Result<String, time::error::Format> {
    value.to_offset(UtcOffset::UTC).format(items)
}

/// RFC3339 без дробной части: `...T12:00:00Z`.
pub fn format_utc_seconds(value: OffsetDateTime) -> Result<String, time::error::Format> {
    format_with(value, NO_FRACTION)
}

/// RFC3339 ровно с 3 знаками дроби: `...T12:00:00.000Z`.
pub fn format_utc_millis(value: OffsetDateTime) -> Result<String, time::error::Format> {
    format_with(value, MILLISECONDS)
}

/// RFC3339 ровно с 6 знаками дроби: `...T12:00:00.000000Z`.
pub fn format_utc_micros(value: OffsetDateTime) -> Result<String, time::error::Format> {
    format_with(value, MICROSECONDS)
}

/// RFC3339 ровно с 9 знаками дроби: `...T12:00:00.000000000Z`.
pub fn format_utc_nanos(value: OffsetDateTime) -> Result<String, time::error::Format> {
    format_with(value, NANOSECONDS)
}

/// chrono `%.f`: без дроби при нулевых нс, иначе 3/6/9 знаков с хвостовыми нулями.
pub fn format_utc_auto(value: OffsetDateTime) -> Result<String, time::error::Format> {
    let utc = value.to_offset(UtcOffset::UTC);
    let nanos = utc.nanosecond();
    let items = match nanos {
        0 => NO_FRACTION,
        n if n % 1_000_000 == 0 => MILLISECONDS,
        n if n % 1_000 == 0 => MICROSECONDS,
        _ => NANOSECONDS,
    };
    utc.format(items)
}

/// `#[serde(with = "flora_shared::time_fmt::serde_rfc3339")]` — обязательное поле.
pub mod serde_rfc3339 {
    use super::*;

    pub fn serialize<S: Serializer>(
        value: &OffsetDateTime,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format_utc_auto(*value).map_err(serde::ser::Error::custom)?)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<OffsetDateTime, D::Error> {
        let raw = String::deserialize(deserializer)?;
        OffsetDateTime::parse(&raw, &Rfc3339).map_err(serde::de::Error::custom)
    }

    struct Formatted(OffsetDateTime);

    impl Serialize for Formatted {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serialize(&self.0, serializer)
        }
    }

    /// `#[serde(with = "flora_shared::time_fmt::serde_rfc3339::option")]`.
    pub mod option {
        use super::*;

        pub fn serialize<S: Serializer>(
            value: &Option<OffsetDateTime>,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            match value {
                Some(value) => serializer.serialize_some(&Formatted(*value)),
                None => serializer.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Option<OffsetDateTime>, D::Error> {
            let raw = Option::<String>::deserialize(deserializer)?;
            raw.map(|raw| OffsetDateTime::parse(&raw, &Rfc3339).map_err(serde::de::Error::custom))
                .transpose()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> OffsetDateTime {
        OffsetDateTime::parse(s, &Rfc3339).expect("test timestamp")
    }

    #[test]
    fn chrono_fraction_rules_are_preserved() {
        assert_eq!(
            format_utc_auto(utc("2026-07-14T11:20:00Z")).unwrap(),
            "2026-07-14T11:20:00Z"
        );
        assert_eq!(
            format_utc_auto(utc("2026-07-14T11:20:00.500Z")).unwrap(),
            "2026-07-14T11:20:00.500Z"
        );
        assert_eq!(
            format_utc_auto(utc("2026-07-14T11:20:00.120Z")).unwrap(),
            "2026-07-14T11:20:00.120Z"
        );
        assert_eq!(
            format_utc_auto(utc("2026-07-14T11:20:00.123456Z")).unwrap(),
            "2026-07-14T11:20:00.123456Z"
        );
        assert_eq!(
            format_utc_auto(utc("2026-07-14T11:20:00.123456789Z")).unwrap(),
            "2026-07-14T11:20:00.123456789Z"
        );
    }

    #[test]
    fn fixed_width_helpers_keep_trailing_zeros() {
        assert_eq!(
            format_utc_millis(utc("2026-07-14T11:20:00Z")).unwrap(),
            "2026-07-14T11:20:00.000Z"
        );
        assert_eq!(
            format_utc_micros(utc("2026-07-14T11:20:00Z")).unwrap(),
            "2026-07-14T11:20:00.000000Z"
        );
        assert_eq!(
            format_utc_seconds(utc("2026-07-14T11:20:00.500Z")).unwrap(),
            "2026-07-14T11:20:00Z"
        );
    }

    #[test]
    fn non_utc_offsets_are_normalized_to_z() {
        assert_eq!(
            format_utc_millis(utc("2026-07-14T13:20:00.500+02:00")).unwrap(),
            "2026-07-14T11:20:00.500Z"
        );
    }

    #[test]
    fn serde_round_trips_and_keeps_chrono_bytes() {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct Sample {
            #[serde(with = "super::serde_rfc3339")]
            at: OffsetDateTime,
            #[serde(with = "super::serde_rfc3339::option")]
            maybe: Option<OffsetDateTime>,
        }

        let value = Sample {
            at: utc("2026-07-14T11:20:00.500Z"),
            maybe: None,
        };
        let json = serde_json::to_string(&value).expect("serializes");
        assert_eq!(json, r#"{"at":"2026-07-14T11:20:00.500Z","maybe":null}"#);
        assert_eq!(
            serde_json::from_str::<Sample>(&json).expect("parses"),
            value
        );
    }
}
