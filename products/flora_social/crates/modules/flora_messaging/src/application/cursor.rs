//! Cursor keyset: base64url(UTF8("{dotnet_ticks}")) — паритет `ConversationService` (C#).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use time::OffsetDateTime;

/// Тики Unix-эпохи в шкале `DateTime.Ticks` (.NET).
const DOTNET_UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

pub fn encode_cursor(at: OffsetDateTime) -> String {
    let ticks = to_dotnet_ticks(at);
    URL_SAFE_NO_PAD.encode(ticks.to_string().as_bytes())
}

pub fn decode_cursor(cursor: Option<&str>) -> Option<OffsetDateTime> {
    let cursor = cursor.filter(|s| !s.is_empty())?;
    let padded = pad_b64(cursor);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(padded.as_bytes())
        .ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let ticks: i64 = text.parse().ok()?;
    from_dotnet_ticks(ticks)
}

fn pad_b64(s: &str) -> String {
    let mut t = s.replace('-', "+").replace('_', "/");
    let pad = (4 - t.len() % 4) % 4;
    t.extend(std::iter::repeat_n('=', pad));
    t
}

fn to_dotnet_ticks(dt: OffsetDateTime) -> i64 {
    let unix_ticks = i64::try_from(dt.unix_timestamp_nanos() / 100).unwrap_or(0);
    unix_ticks.saturating_add(DOTNET_UNIX_EPOCH_TICKS)
}

fn from_dotnet_ticks(ticks: i64) -> Option<OffsetDateTime> {
    let unix_nanos = ticks
        .checked_sub(DOTNET_UNIX_EPOCH_TICKS)?
        .checked_mul(100)?;
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(unix_nanos)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::format_description::well_known::Rfc3339;

    #[test]
    fn cursor_roundtrip() {
        let at = OffsetDateTime::parse("2026-07-13T12:00:00.123Z", &Rfc3339).expect("timestamp");
        let enc = encode_cursor(at);
        let dec = decode_cursor(Some(&enc)).expect("decode");
        assert_eq!(dec, at);
    }
}
