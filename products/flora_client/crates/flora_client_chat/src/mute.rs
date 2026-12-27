//! Conversation mute entries and the Russian countdown tooltip.
//!
//! Mirrors `packages/flora_client_core/src/messaging/conversation_mute.ts`. The server overlay only
//! stores a boolean; «until» is a local countdown with no server-side auto-unmute.

/// Default «На время» duration while the settings screen does not pick one (8 hours).
pub const CONVERSATION_MUTE_DEFAULT_DURATION_MS: i64 = 8 * 60 * 60 * 1_000;

/// Mute entry of one conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationMuteEntry {
    /// Muted forever.
    Forever,
    /// Muted until the given epoch milliseconds.
    Until {
        /// Epoch milliseconds when the mute expires.
        until_ms: i64,
    },
}

/// `isConversationMuteActive`.
#[must_use]
pub fn is_conversation_mute_active(entry: ConversationMuteEntry, now_ms: i64) -> bool {
    match entry {
        ConversationMuteEntry::Forever => true,
        ConversationMuteEntry::Until { until_ms } => until_ms > now_ms,
    }
}

fn plural_ru(n: i64, forms: [&'static str; 3]) -> &'static str {
    let abs = n.unsigned_abs() % 100;
    let last = abs % 10;
    if abs > 10 && abs < 20 {
        return forms[2];
    }
    if last == 1 {
        return forms[0];
    }
    if (2..=4).contains(&last) {
        return forms[1];
    }
    forms[2]
}

/// `formatConversationMuteTooltip`.
#[must_use]
pub fn format_conversation_mute_tooltip(entry: ConversationMuteEntry, now_ms: i64) -> String {
    let until_ms = match entry {
        ConversationMuteEntry::Forever => return "бессрочно".to_string(),
        ConversationMuteEntry::Until { until_ms } => until_ms,
    };
    let remaining_ms = until_ms.saturating_sub(now_ms);
    if remaining_ms <= 0 {
        return "Заглушение истекает".to_string();
    }

    let total_sec = remaining_ms.saturating_add(999) / 1_000;
    let days = total_sec / 86_400;
    let hours = (total_sec % 86_400) / 3_600;
    let mins = (total_sec % 3_600) / 60;

    if days > 0 {
        return format!(
            "Осталось {days} {}",
            plural_ru(days, ["день", "дня", "дней"])
        );
    }
    if hours > 0 && mins > 0 {
        return format!(
            "Осталось {hours} {} {mins} {}",
            plural_ru(hours, ["час", "часа", "часов"]),
            plural_ru(mins, ["минута", "минуты", "минут"])
        );
    }
    if hours > 0 {
        return format!(
            "Осталось {hours} {}",
            plural_ru(hours, ["час", "часа", "часов"])
        );
    }
    if mins > 0 {
        return format!(
            "Осталось {mins} {}",
            plural_ru(mins, ["минута", "минуты", "минут"])
        );
    }
    "Осталось меньше минуты".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forever_is_always_active() {
        assert!(is_conversation_mute_active(
            ConversationMuteEntry::Forever,
            1_000
        ));
        assert_eq!(
            format_conversation_mute_tooltip(ConversationMuteEntry::Forever, 1_000),
            "бессрочно"
        );
    }

    #[test]
    fn until_is_active_only_before_the_deadline() {
        let entry = ConversationMuteEntry::Until { until_ms: 2_000 };
        assert!(is_conversation_mute_active(entry, 1_999));
        assert!(!is_conversation_mute_active(entry, 2_000));
        assert!(!is_conversation_mute_active(entry, 2_001));
        assert_eq!(
            format_conversation_mute_tooltip(entry, 2_000),
            "Заглушение истекает"
        );
    }

    #[test]
    fn formats_days_hours_minutes_and_seconds() {
        let now = 0;
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until {
                    until_ms: 2 * 86_400 * 1_000
                },
                now
            ),
            "Осталось 2 дня"
        );
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until {
                    until_ms: 21 * 3_600 * 1_000
                },
                now
            ),
            "Осталось 21 час"
        );
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until {
                    until_ms: 3 * 3_600 * 1_000 + 5 * 60 * 1_000
                },
                now
            ),
            "Осталось 3 часа 5 минут"
        );
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until {
                    until_ms: 25 * 60 * 1_000
                },
                now
            ),
            "Осталось 25 минут"
        );
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until { until_ms: 59_999 },
                now
            ),
            "Осталось 1 минута"
        );
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until { until_ms: 50_000 },
                now
            ),
            "Осталось меньше минуты"
        );
    }

    #[test]
    fn plural_edge_cases_match_the_russian_rules() {
        assert_eq!(plural_ru(i64::MIN, ["день", "дня", "дней"]), "дней");
        assert_eq!(plural_ru(i64::MAX, ["день", "дня", "дней"]), "дней");
        for (value, expected) in [
            (1, "день"),
            (2, "дня"),
            (4, "дня"),
            (5, "дней"),
            (11, "дней"),
            (12, "дней"),
            (14, "дней"),
            (21, "день"),
            (22, "дня"),
            (25, "дней"),
            (101, "день"),
            (111, "дней"),
        ] {
            assert_eq!(plural_ru(value, ["день", "дня", "дней"]), expected);
        }
    }

    #[test]
    fn extreme_deadlines_do_not_overflow_or_panic() {
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until { until_ms: i64::MAX },
                0
            ),
            "Осталось 106751991167 дней"
        );
        assert_eq!(
            format_conversation_mute_tooltip(
                ConversationMuteEntry::Until { until_ms: i64::MIN },
                1
            ),
            "Заглушение истекает"
        );
    }
}
