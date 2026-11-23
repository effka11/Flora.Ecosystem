//! Chat-list group previews and the group member-count label.
//!
//! Mirrors `packages/flora_client_core/src/messaging/group_list_preview.ts` and the
//! `formatGroupMembersLabel` helper of `group_conversation_types.ts`.

/// Server-backed FSCP-G group chat member cap.
pub const GROUP_CHAT_MAX_MEMBERS: usize = 128;

/// UI fallback when the peer display name is unknown (never a username).
pub const GROUP_LIST_UNKNOWN_SENDER_LABEL: &str = "Участник";

/// Maximum preview length in UTF-16 code units.
pub const GROUP_LIST_PREVIEW_MAX_LEN: usize = 80;

const DECRYPT_FAIL_LABEL: &str = "[ не удалось расшифровать ]";

fn truncate_utf16(value: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for character in value.chars() {
        let width = character.len_utf16();
        if units + width > max_units {
            break;
        }
        units += width;
        out.push(character);
    }
    out
}

/// `formatGroupListPreview`: `Вы: …` / `{displayName}: …` / `Участник: …`.
#[must_use]
pub fn format_group_list_preview(
    preview: &str,
    is_from_me: bool,
    sender_display_name: Option<&str>,
) -> String {
    let body = preview.trim();
    if body == "Расшифровка…" {
        return body.to_string();
    }
    if body.is_empty() || body == "…" {
        return "Нет сообщений".to_string();
    }
    let truncated = if body.encode_utf16().count() > GROUP_LIST_PREVIEW_MAX_LEN {
        format!("{}…", truncate_utf16(body, GROUP_LIST_PREVIEW_MAX_LEN))
    } else {
        body.to_string()
    };
    let normalized = if truncated == "🔒" {
        DECRYPT_FAIL_LABEL.to_string()
    } else {
        truncated
    };
    if is_from_me {
        return format!("Вы: {normalized}");
    }
    let name = sender_display_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(GROUP_LIST_UNKNOWN_SENDER_LABEL);
    format!("{name}: {normalized}")
}

/// `formatGroupMembersLabel`: Russian plural for «N участник(а/ов)».
#[must_use]
pub fn format_group_members_label(count: i64) -> String {
    let n = count.max(0);
    let mod10 = n % 10;
    let mod100 = n % 100;
    if mod10 == 1 && mod100 != 11 {
        return format!("{n} участник");
    }
    if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        return format!("{n} участника");
    }
    format!("{n} участников")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_group_previews_with_the_sender() {
        assert_eq!(
            format_group_list_preview("привет", false, Some("Аня")),
            "Аня: привет"
        );
        assert_eq!(
            format_group_list_preview("привет", true, Some("Аня")),
            "Вы: привет"
        );
        assert_eq!(
            format_group_list_preview("привет", false, Some("  ")),
            "Участник: привет"
        );
        assert_eq!(
            format_group_list_preview("привет", false, None),
            "Участник: привет"
        );
    }

    #[test]
    fn special_previews_are_not_prefixed() {
        assert_eq!(
            format_group_list_preview("Расшифровка…", false, Some("Аня")),
            "Расшифровка…"
        );
        assert_eq!(
            format_group_list_preview("", false, Some("Аня")),
            "Нет сообщений"
        );
        assert_eq!(format_group_list_preview("…", true, None), "Нет сообщений");
        assert_eq!(
            format_group_list_preview("🔒", false, Some("Аня")),
            "Аня: [ не удалось расшифровать ]"
        );
    }

    #[test]
    fn long_previews_are_truncated_at_eighty_utf16_units() {
        let long = "я".repeat(100);
        let formatted = format_group_list_preview(&long, true, None);
        assert_eq!(formatted, format!("Вы: {}…", "я".repeat(80)));
    }

    #[test]
    fn member_label_uses_russian_plurals() {
        for (count, expected) in [
            (0, "0 участников"),
            (1, "1 участник"),
            (2, "2 участника"),
            (4, "4 участника"),
            (5, "5 участников"),
            (11, "11 участников"),
            (12, "12 участников"),
            (14, "14 участников"),
            (21, "21 участник"),
            (22, "22 участника"),
            (25, "25 участников"),
            (101, "101 участник"),
            (111, "111 участников"),
            (-3, "0 участников"),
        ] {
            assert_eq!(format_group_members_label(count), expected);
        }
    }

    #[test]
    fn group_member_cap_is_the_server_value() {
        assert_eq!(GROUP_CHAT_MAX_MEMBERS, 128);
    }
}
