package social.flora.mobile.shell

import androidx.compose.foundation.clickable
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
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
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
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellProfileError
import social.flora.mobile.shell.auth.normalizeProfileUsername
import social.flora.mobile.shell.auth.profileSubmitError
import social.flora.mobile.shell.auth.validateProfile

/**
 * Debug `complete_profile` surface (source:
 * `apps/mobile/app/(auth)/complete-profile.tsx`).
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/complete_profile.json`: every box is a whole number of
 * fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id. Validation is local and synchronous; a valid
 * form ends in the source generic save error because the profile API is not
 * connected to the debug shell before the DPoP token-binding gate closes.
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

    Column(
        modifier = modifier
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(
                start = FloraShellGrid.cells(boxes.INSET_LEFT),
                end = FloraShellGrid.cells(boxes.INSET_RIGHT),
            ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.NAME_GAP)))

        OutlinedTextField(
            value = displayName,
            onValueChange = { displayName = it },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag("name_field"),
            placeholder = {
                Text(stringResource(R.string.flora_shell_complete_profile_name_placeholder))
            },
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Words,
                imeAction = ImeAction.Next,
            ),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.USERNAME_GAP)))

        OutlinedTextField(
            value = username,
            onValueChange = { value -> username = normalizeProfileUsername(value) },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag("username_field"),
            placeholder = {
                Text(stringResource(R.string.flora_shell_complete_profile_username_placeholder))
            },
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { submit() }),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SUBMIT_GAP)))

        Button(
            onClick = { submit() },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SUBMIT_HEIGHT))
                .testTag("submit"),
        ) {
            Text(stringResource(R.string.flora_shell_complete_profile_submit))
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag("error"),
        ) {
            val currentError = error
            if (currentError != null) {
                Text(
                    text = stringResource(currentError.messageRes()),
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { liveRegion = LiveRegionMode.Polite },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                    textAlign = TextAlign.Start,
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.BACK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.BACK_HEIGHT))
                .testTag("back_link")
                .clickable(onClick = onBack),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_complete_profile_back),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.primary,
                textAlign = TextAlign.Center,
                textDecoration = TextDecoration.Underline,
            )
        }
    }
}

private fun ShellProfileError.messageRes(): Int = when (this) {
    ShellProfileError.NameRequired -> R.string.flora_shell_complete_profile_error_name_required
    ShellProfileError.UsernameRequired -> R.string.flora_shell_complete_profile_error_username_required
    ShellProfileError.UsernameInvalid -> R.string.flora_shell_complete_profile_error_username_invalid
    ShellProfileError.SaveFailed -> R.string.flora_shell_complete_profile_error_save
}
