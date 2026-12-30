package social.flora.mobile.feature.settings

import java.net.URLEncoder
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import social.flora.ffi.FloraApiClient
import social.flora.mobile.feature.common.stripLeadingAt

/**
 * Settings API over the `api.request` proxy. Paths mirror
 * `packages/flora_client_core/src/{auth,social,social_ext}.ts`:
 * - `GET /api/auth/me` (`apiGetMe`),
 * - `PATCH /api/auth/profile` (`apiUpdateProfile`),
 * - `DELETE /api/auth/profile/avatar` (`apiDeleteAvatar`),
 * - `GET/PATCH /api/auth/me/privacy` (`apiGetPrivacySettings`, `apiUpdatePrivacySettings`),
 * - `GET/PATCH /api/auth/me/feed-settings` (`apiGetFeedSettings`, `apiUpdateFeedSettings`),
 * - `DELETE /api/auth/me/feed/not-interested` (`apiClearNotInterested`),
 * - hidden authors / dismissed communities (`apiGetHiddenFeedAuthors`, `apiUnhideFeedAuthor`,
 *   `apiGetDismissedCommunities`, `apiUndismissCommunity`),
 * - security (`apiGetSecurityStatus`, email/phone/password change, account deletion),
 * - blocklist (`apiGetBlocklist`, `apiBlockUser`, `apiUnblockUser`).
 *
 * Multipart avatar upload (`POST /api/auth/profile/avatar`) stays with the
 * media pipeline, matching the profile wave compromise: a selected photo is
 * previewed locally and not uploaded in this wave.
 */
class SettingsApi(private val api: FloraApiClient) {
    suspend fun getMe(): SettingsMe? {
        val result = api.getAuthMe()
        if (!result.isSuccess) return null
        return parseSettingsMe(result.body)
    }

    suspend fun updateProfile(
        displayName: String,
        username: String,
        status: String,
        birthDate: String,
    ): SettingsMe? {
        val body = buildJsonObject {
            put("displayName", displayName)
            put("username", username)
            put("status", status)
            put("birthDate", birthDate)
        }
        val result = api.patch("/api/auth/profile", body)
        if (!result.isSuccess) return null
        api.invalidateAuthMe()
        return getMe()
    }

    suspend fun deleteAvatar(): Boolean {
        val result = api.delete("/api/auth/profile/avatar")
        if (result.isSuccess) api.invalidateAuthMe()
        return result.isSuccess
    }

    suspend fun getPrivacySettings(): SettingsPrivacyDraft? {
        val result = api.get("/api/auth/me/privacy")
        if (!result.isSuccess) return null
        return parseSettingsPrivacy(result.body)
    }

    suspend fun updatePrivacySettings(draft: SettingsPrivacyDraft): SettingsPrivacyDraft? {
        val body = buildJsonObject {
            put("friendsVisibility", draft.friendsVisibility.value)
            put("subscriptionsVisibility", draft.subscriptionsVisibility.value)
            put("postsVisibility", draft.postsVisibility.value)
            put("likesVisibility", draft.likesVisibility.value)
            put("repostsVisibility", draft.repostsVisibility.value)
            put("messagesFrom", draft.messagesFrom.value)
            put("commentsFrom", draft.commentsFrom.value)
            put("onlineFriends", draft.onlineFriends.value)
            put("onlineStrangers", draft.onlineStrangers.value)
        }
        val result = api.patch("/api/auth/me/privacy", body)
        if (!result.isSuccess) return null
        return parseSettingsPrivacy(result.body) ?: draft
    }

    suspend fun getFeedSettings(): SettingsFeedDraft? {
        val result = api.get("/api/auth/me/feed-settings")
        if (!result.isSuccess) return null
        return parseSettingsFeed(result.body)
    }

    suspend fun updateFeedSettings(draft: SettingsFeedDraft): SettingsFeedDraft? {
        val body = buildJsonObject {
            put("freshness", draft.freshness.value)
            put("exploration", draft.exploration.value)
            put("showReposts", draft.showReposts)
            put("communityPosts", draft.communityPosts)
            put("seenPosts", draft.seenPosts.value)
            put("authorDiversity", draft.authorDiversity.value)
        }
        val result = api.patch("/api/auth/me/feed-settings", body)
        if (!result.isSuccess) return null
        return parseSettingsFeed(result.body) ?: draft
    }

    suspend fun clearNotInterested(): Boolean =
        api.delete("/api/auth/me/feed/not-interested").isSuccess

    suspend fun getHiddenAuthors(): List<SettingsHiddenAuthor>? {
        val result = api.get("/api/auth/me/feed/hidden-authors")
        if (!result.isSuccess) return null
        return parseSettingsHiddenAuthors(result.body)
    }

    suspend fun unhideAuthor(userUuid: String): Boolean =
        api.delete("/api/auth/feed/authors/${encodeSegment(userUuid)}/hide").isSuccess

    suspend fun getDismissedCommunities(): List<SettingsHiddenCommunity>? {
        val result = api.get("/api/auth/me/feed/dismissed-communities")
        if (!result.isSuccess) return null
        return parseSettingsHiddenCommunities(result.body)
    }

    suspend fun undismissCommunity(communityId: String): Boolean =
        api.delete("/api/auth/communities/${encodeSegment(communityId)}/dismiss").isSuccess

    suspend fun getSecurityStatus(): SettingsSecurityStatus? {
        val result = api.get("/api/auth/me/security")
        if (!result.isSuccess) return null
        return parseSettingsSecurityStatus(result.body)
    }

    suspend fun beginEmailChange(password: String, newEmail: String): SettingsEmailChange? {
        val body = buildJsonObject {
            put("password", password)
            put("newEmail", newEmail)
        }
        val result = api.post("/api/auth/me/email/change", body)
        if (!result.isSuccess) return null
        return parseSettingsEmailChange(result.body)
    }

    suspend fun confirmEmailChange(changeToken: String, code: String): String? {
        val body = buildJsonObject {
            put("changeToken", changeToken)
            put("code", code)
        }
        val result = api.post("/api/auth/me/email/confirm", body)
        if (!result.isSuccess) return null
        val obj = result.body as? kotlinx.serialization.json.JsonObject
        val email = (obj?.get("email") ?: obj?.get("Email")) as? kotlinx.serialization.json.JsonPrimitive
        return email?.takeIf { it.isString }?.content.orEmpty()
    }

    suspend fun changePhone(password: String, phone: String): Boolean {
        val body = buildJsonObject {
            put("password", password)
            put("phone", phone)
        }
        return api.patch("/api/auth/me/phone", body).isSuccess
    }

    suspend fun changePassword(currentPassword: String, newPassword: String): Boolean {
        val body = buildJsonObject {
            put("currentPassword", currentPassword)
            put("newPassword", newPassword)
        }
        return api.patch("/api/auth/me/password", body).isSuccess
    }

    suspend fun deleteAccount(password: String): Boolean {
        val body = buildJsonObject { put("password", password) }
        return api.post("/api/auth/delete-account", body).isSuccess
    }

    suspend fun getBlocklist(): List<SettingsBlocklistEntry>? {
        val result = api.get("/api/auth/me/blocks")
        if (!result.isSuccess) return null
        return parseSettingsBlocklist(result.body)
    }

    suspend fun blockUser(username: String): Boolean {
        val name = encodeSegment(stripLeadingAt(username.trim()))
        if (name.isEmpty()) return false
        return api.post("/api/auth/me/blocks/$name", buildJsonObject {}).isSuccess
    }

    suspend fun unblockUser(username: String): Boolean {
        val name = encodeSegment(stripLeadingAt(username.trim()))
        if (name.isEmpty()) return false
        return api.delete("/api/auth/me/blocks/$name").isSuccess
    }

    private fun encodeSegment(value: String): String =
        URLEncoder.encode(value.trim(), "UTF-8").replace("+", "%20")
}
