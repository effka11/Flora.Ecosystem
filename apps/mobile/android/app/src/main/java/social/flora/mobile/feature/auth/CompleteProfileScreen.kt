package social.flora.mobile.feature.auth

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import social.flora.ffi.FloraSessionState
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

/** Login identifier that still needs a profile: display name + username. */
@Composable
fun CompleteProfileScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current
    val sessionState by runtime.sessionStore.state.collectAsStateWithLifecycle()

    var displayName by rememberSaveable { mutableStateOf("") }
    var username by rememberSaveable { mutableStateOf("") }
    var errorKey by rememberSaveable { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }

    fun submit() {
        if (busy) return
        val issue = validateCompleteProfile(displayName, username)
        if (issue != null) {
            errorKey = issue.messageKey
            return
        }
        errorKey = null
        focusManager.clearFocus()
        busy = true
        val name = displayName.trim()
        val handle = normalizeUsername(username)
        scope.launch {
            val step = completeProfileStepResult(
                runtime.sessionStore.completeProfile(name, handle),
            )
            busy = false
            when (step) {
                ProfileStepResult.Saved -> runtime.navigator.navigate(
                    FloraRoute(FloraSurface.FEED),
                    replace = true,
                )

                is ProfileStepResult.Failed -> errorKey = step.errorKey
            }
        }
    }

    fun leaveToLogin() {
        if (busy) return
        errorKey = null
        focusManager.clearFocus()
        busy = true
        scope.launch {
            val outcome = runtime.sessionStore.signOut()
            busy = false
            val failedKey = signOutFailedKey(outcome)
            if (failedKey != null) {
                errorKey = failedKey
            } else {
                displayName = ""
                username = ""
                runtime.navigator.navigate(FloraRoute(FloraSurface.LOGIN), replace = true)
            }
        }
    }

    val blockedState = sessionState as? FloraSessionState.Blocked
    if (blockedState != null) {
        AccountBlockedWall(
            runtime = runtime,
            state = blockedState,
            onLoggedOut = {
                errorKey = null
                displayName = ""
                username = ""
            },
        )
        return
    }

    LaunchedEffect(sessionState) {
        when (val state = sessionState) {
            is FloraSessionState.Authenticated -> if (!state.requiresProfileCompletion) {
                focusManager.clearFocus()
                runtime.navigator.navigate(FloraRoute(FloraSurface.FEED), replace = true)
            }

            FloraSessionState.UpgradeRequired ->
                runtime.navigator.navigate(FloraRoute(FloraSurface.UPGRADE_REQUIRED), replace = true)

            else -> Unit
        }
    }

    BackHandler {
        if (!busy) leaveToLogin()
    }

    val errorMessage = errorKey?.let { strings.get(it) }

    AuthScreenScaffold(
        surface = FloraSurface.COMPLETE_PROFILE,
        modifier = Modifier.fillMaxSize(),
    ) {
        AuthScreenLayout(
            loading = busy,
            error = errorMessage,
            onErrorDismiss = { errorKey = null },
        ) {
            AuthLogo()

            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                AuthField(
                    icon = AuthIcon.USER,
                    placeholder = strings.get("mobile.complete_profile.name"),
                    value = displayName,
                    onValueChange = { if (!busy) displayName = it },
                    editable = !busy,
                    whiteTheme = true,
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.Words,
                        keyboardType = KeyboardType.Text,
                    ),
                    imeAction = ImeAction.Next,
                    keyboardActions = KeyboardActions(
                        onNext = { focusManager.moveFocus(FocusDirection.Down) },
                    ),
                    testTag = "name_field_input",
                )

                AuthField(
                    icon = AuthIcon.AT,
                    placeholder = strings.get("mobile.complete_profile.username"),
                    value = username,
                    onValueChange = { if (!busy) username = normalizeUsername(it) },
                    editable = !busy,
                    whiteTheme = true,
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.None,
                        keyboardType = KeyboardType.Text,
                    ),
                    imeAction = ImeAction.Done,
                    keyboardActions = KeyboardActions(onDone = { submit() }),
                    testTag = "username_field_input",
                )

                AuthSubmitButton(
                    label = strings.get("mobile.complete_profile.submit"),
                    loading = busy,
                    whiteTheme = true,
                    onClick = { submit() },
                )
            }

            AuthFooterLinks(
                variant = AuthFooterVariant.PROFILE,
                enabled = !busy,
                onBack = { leaveToLogin() },
            )
        }
    }
}
