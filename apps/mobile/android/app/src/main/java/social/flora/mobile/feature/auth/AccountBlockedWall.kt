package social.flora.mobile.feature.auth

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.Locale
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.ffi.FloraSessionState
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.ui.FloraScreenRoot
import social.flora.ui.FloraText
import social.flora.ui.floraTextStyle

/**
 * Full-screen wall for a blocked account: title, duration/body copy from the
 * session state and the single logout action. Back is consumed because the
 * wall sits above the auth flow and only logout leaves it.
 */
@Composable
fun AccountBlockedWall(
    runtime: FloraRuntime,
    state: FloraSessionState.Blocked,
    onLoggedOut: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val locale by runtime.locale.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var errorKey by remember { mutableStateOf<String?>(null) }

    val javaLocale = remember(locale) { Locale.forLanguageTag(locale.lang) }
    val body = remember(state, locale) {
        accountBlockedBody(state) { untilMs ->
            formatAccountBlockedUntil(untilMs, javaLocale)
        }
    }
    val bodyText = strings.get(body.key, body.args)
    val errorText = errorKey?.let { strings.get(it) }

    fun logout() {
        if (busy) return
        errorKey = null
        busy = true
        scope.launch {
            val outcome = runtime.sessionStore.signOut()
            busy = false
            val failedKey = signOutFailedKey(outcome)
            if (failedKey != null) {
                errorKey = failedKey
            } else {
                onLoggedOut()
            }
        }
    }

    BackHandler {
        // The blocked account can only leave the wall through logout.
    }

    FloraScreenRoot(modifier) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg)
                .imePadding()
                .padding(horizontal = sPx(24).dp, vertical = sPx(32).dp)
                .testTag("account_blocked_wall")
                .semantics { liveRegion = LiveRegionMode.Polite },
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .align(Alignment.Center),
                verticalArrangement = Arrangement.spacedBy(sPx(16).dp),
            ) {
                FloraText(
                    text = strings.get("mobile.account_blocked.title"),
                    style = floraTextStyle(
                        n = 22,
                        lineHeightRatio = 1.25f,
                        letterSpacingN = 0.54,
                        weight = FontWeight.Light,
                        color = palette.textPrimary,
                    ),
                    color = palette.textPrimary,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                FloraText(
                    text = bodyText,
                    style = floraTextStyle(
                        n = 15,
                        lineHeightRatio = 1.45f,
                        letterSpacingN = 0.45,
                        weight = FontWeight.Light,
                        color = palette.textSecondary,
                    ),
                    color = palette.textSecondary,
                    maxLines = 4,
                    overflow = TextOverflow.Ellipsis,
                )
                if (errorText != null) {
                    FloraText(
                        text = errorText,
                        style = floraTextStyle(
                            n = 12,
                            lineHeightRatio = 1.35f,
                            color = palette.signal,
                        ),
                        color = palette.signal,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.semantics {
                            liveRegion = LiveRegionMode.Assertive
                        },
                    )
                }
                BlockedLogoutButton(
                    label = strings.get("mobile.account_blocked.logout"),
                    description = strings.get("mobile.account_blocked.logout_label"),
                    busy = busy,
                    onClick = { logout() },
                )
            }
        }
    }
}

@Composable
private fun BlockedLogoutButton(
    label: String,
    description: String,
    busy: Boolean,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(8).dp)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(sPx(48).dp)
            .clip(shape)
            .border(1.dp, palette.signal.copy(alpha = 0.55f), shape)
            .clickable(enabled = !busy, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .testTag("account_blocked_logout_button"),
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(
                modifier = Modifier.size(sPx(22).dp),
                color = palette.signal,
                strokeWidth = sPx(2).dp,
            )
        } else {
            FloraText(
                text = label,
                style = floraTextStyle(
                    n = 14,
                    lineHeightRatio = 1.2f,
                    letterSpacingN = 0.42,
                    weight = FontWeight.Light,
                    color = palette.signal,
                ),
                color = palette.signal,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
