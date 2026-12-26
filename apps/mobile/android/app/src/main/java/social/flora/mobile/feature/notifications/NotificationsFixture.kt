package social.flora.mobile.feature.notifications

import java.util.Locale

/**
 * Deterministic preview rows matching the RN visual-parity baseline for the
 * `notifications` surface. Used only with the debug extra
 * `flora_shell_fixture=notifications`; the real API path stays default.
 */
object NotificationsFixture {
    private val items: List<NotificationItem> = listOf(
        NotificationItem(
            uuid = "00000000-0000-4000-8000-000000000001",
            type = "like",
            category = "social",
            text = "Void, Morrow и ещё 3 оценили ваш пост",
            createdAt = "2025-11-16T12:00:00Z",
            isRead = true,
            postUuid = "00000000-0000-4000-8000-000000000101",
            commentUuid = null,
        ),
        NotificationItem(
            uuid = "00000000-0000-4000-8000-000000000002",
            type = "app_update",
            category = "developer",
            text = "Новая версия Android - 0.15.0-alpha",
            createdAt = "2025-11-08T12:00:00Z",
            isRead = true,
            postUuid = null,
            commentUuid = null,
        ),
        NotificationItem(
            uuid = "00000000-0000-4000-8000-000000000003",
            type = "follow",
            category = "social",
            text = "@mentos323 и @iiskrix подписались на вас",
            createdAt = "2025-10-17T12:00:00Z",
            isRead = true,
            postUuid = null,
            commentUuid = null,
        ),
        NotificationItem(
            uuid = "00000000-0000-4000-8000-000000000004",
            type = "reply",
            category = "social",
            text = "Mike ответил(а) в обсуждении",
            createdAt = "2025-10-11T12:00:00Z",
            isRead = true,
            postUuid = "00000000-0000-4000-8000-000000000102",
            commentUuid = "00000000-0000-4000-8000-000000000202",
        ),
        NotificationItem(
            uuid = "00000000-0000-4000-8000-000000000005",
            type = "app_update",
            category = "developer",
            text = "Новая версия Android - 0.14.0-alpha",
            createdAt = "2025-10-09T12:00:00Z",
            isRead = true,
            postUuid = null,
            commentUuid = null,
        ),
        NotificationItem(
            uuid = "00000000-0000-4000-8000-000000000006",
            type = "app_update",
            category = "developer",
            text = "Новая версия Android - 0.13.3-alpha",
            createdAt = "2025-08-28T12:00:00Z",
            isRead = true,
            postUuid = null,
            commentUuid = null,
        ),
    )

    /** Applies the category tab and search query the same way the API does. */
    fun list(category: String, search: String): List<NotificationItem> {
        val query = search.trim().lowercase(Locale.ROOT)
        return items.filter { item ->
            (category == "all" || item.category == category) &&
                (query.isEmpty() || item.text.lowercase(Locale.ROOT).contains(query))
        }
    }
}
