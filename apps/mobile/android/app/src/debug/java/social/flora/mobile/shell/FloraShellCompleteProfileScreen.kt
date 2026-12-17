package social.flora.mobile.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellProfileError
import social.flora.mobile.shell.auth.normalizeProfileUsername
import social.flora.mobile.shell.auth.profileSubmitError
import social.flora.mobile.shell.auth.validateProfile
import social.flora.mobile.shell.chrome.FloraAuthBackLink
import social.flora.mobile.shell.chrome.FloraAuthErrorToast
import social.flora.mobile.shell.chrome.FloraAuthField
import social.flora.mobile.shell.chrome.FloraAuthFieldIcon
import social.flora.mobile.shell.chrome.FloraAuthLogo
import social.flora.mobile.shell.chrome.FloraAuthSubmitButton

/** Box ids of `design/layout/mobile/complete_profile.json` exposed as Compose test tags. */
internal object FloraShellCompleteProfileTags {
    const val LOGO = "logo"
    const val NAME_FIELD = "name_field"
    const val USERNAME_FIELD = "username_field"
    const val SUBMIT = "submit"
    const val BACK_LINK = "back_link"
    const val ERROR = "error"
}

/**
 * Screen opened by the profile-mode back link, mirroring the source
 * `logout(false)` followed by `router.replace("/(auth)/login")`.
 */
internal val COMPLETE_PROFILE_BACK_TARGET: FloraShellScreen = FloraShellScreen.SignIn

internal fun profileErrorMessageRes(error: ShellProfileError): Int = when (error) {
    ShellProfileError.NameRequired -> R.string.flora_shell_complete_profile_error_name_required
    ShellProfileError.UsernameRequired -> R.string.flora_shell_complete_profile_error_username_required
    ShellProfileError.UsernameInvalid -> R.string.flora_shell_complete_profile_error_username_invalid
    ShellProfileError.SaveFailed -> R.string.flora_shell_complete_profile_error_save
}

/**
 * Debug `complete_profile` surface (source:
 * `apps/mobile/app/(auth)/complete-profile.tsx`, `components/auth` and `styles.ts`).
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/complete_profile.json`: every box is a whole number of
 * fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id. The content reuses the shared auth chrome:
 * centered `FLORA ID` logo, white-theme underline fields, the pill submit, the
 * profile-mode back link and the error toast anchored at the bottom of the
 * error box. Validation is local and synchronous; a valid form ends in the
 * source generic save error because the profile API is not connected to the
 * debug shell before the DPoP token-binding gate closes.
 */
@Composable
internal fun CompleteProfileScreen(modifier: Modifier, onBack: () -> Unit) {
    var displayName by rememberSaveable { mutableStateOf("") }
    var username by rememberSaveable { mutableStateOf("") }
    var error by remember { mutableStateOf<ShellProfileError?>(null) }
    val boxes = FloraShellGrid.CompleteProfile

    fun submit() {
        error = profileSubmitError(validateProfile(displayName = displayName, username = username))
    }

    val errorRes = error?.let(::profileErrorMessageRes)
    val errorMessage = if (errorRes != null) stringResource(errorRes) else null

    Column(
        modifier = modifier
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(
                start = FloraShellGrid.cells(boxes.INSET_LEFT),
                end = FloraShellGrid.cells(boxes.INSET_RIGHT),
            ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LOGO_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LOGO_HEIGHT))
                .testTag(FloraShellCompleteProfileTags.LOGO),
            contentAlignment = Alignment.Center,
        ) {
            FloraAuthLogo(modifier = Modifier.fillMaxWidth())
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.NAME_GAP)))

        FloraAuthField(
            value = displayName,
            onValueChange = { displayName = it },
            placeholder = stringResource(R.string.flora_shell_complete_profile_name_placeholder),
            icon = FloraAuthFieldIcon.User,
            whiteTheme = true,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag(FloraShellCompleteProfileTags.NAME_FIELD),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Words,
                imeAction = ImeAction.Next,
            ),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.USERNAME_GAP)))

        FloraAuthField(
            value = username,
            onValueChange = { value -> username = normalizeProfileUsername(value) },
            placeholder = stringResource(
                R.string.flora_shell_complete_profile_username_placeholder,
            ),
            icon = FloraAuthFieldIcon.At,
            whiteTheme = true,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag(FloraShellCompleteProfileTags.USERNAME_FIELD),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { submit() }),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SUBMIT_GAP)))

        FloraAuthSubmitButton(
            label = stringResource(R.string.flora_shell_complete_profile_submit),
            onClick = { submit() },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SUBMIT_HEIGHT))
                .testTag(FloraShellCompleteProfileTags.SUBMIT),
            whiteTheme = true,
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.BACK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.BACK_HEIGHT))
                .testTag(FloraShellCompleteProfileTags.BACK_LINK),
            contentAlignment = Alignment.Center,
        ) {
            FloraAuthBackLink(
                text = stringResource(R.string.flora_shell_complete_profile_back),
                onClick = onBack,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag(FloraShellCompleteProfileTags.ERROR),
        ) {
            FloraAuthErrorToast(
                message = errorMessage,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth(),
            )
        }
    }
}
