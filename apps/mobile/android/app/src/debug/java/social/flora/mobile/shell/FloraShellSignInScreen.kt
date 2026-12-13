package social.flora.mobile.shell

import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellAuthFailure
import social.flora.mobile.shell.auth.ShellFieldError
import social.flora.mobile.shell.auth.ShellSessionState
import social.flora.mobile.shell.auth.validateCredentials

/**
 * Debug sign-in form. Validation is local and synchronous; the submit goes
 * through the session controller, which currently ends in `Unavailable`.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/login.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id.
 */
@Composable
internal fun SignInScreen(
    modifier: Modifier,
    session: ShellSessionState,
    onSubmit: (email: String, password: String) -> Unit,
) {
    var email by rememberSaveable { mutableStateOf("") }
    var password by rememberSaveable { mutableStateOf("") }
    var passwordVisible by rememberSaveable { mutableStateOf(false) }
    var emailError by remember { mutableStateOf<ShellFieldError?>(null) }
    var passwordError by remember { mutableStateOf<ShellFieldError?>(null) }

    val signingIn = session is ShellSessionState.SigningIn
    val failure = (session as? ShellSessionState.Failed)?.reason
    val boxes = FloraShellGrid.SignIn

    fun submit() {
        val validation = validateCredentials(email = email, password = password)
        emailError = validation.emailError
        passwordError = validation.passwordError
        if (!validation.hasErrors) {
            onSubmit(email.trim(), password)
        }
    }

    Column(
        modifier = modifier
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(
                start = FloraShellGrid.cells(boxes.FIELD_LEFT),
                end = FloraShellGrid.cells(boxes.FIELD_RIGHT_INSET),
            ),
        verticalArrangement = Arrangement.Top,
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMAIL_GAP)))

        val currentEmailError = emailError
        val emailSupportingText: (@Composable () -> Unit)? = if (currentEmailError != null) {
            {
                Text(
                    text = stringResource(currentEmailError.messageRes()),
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        } else {
            null
        }
        OutlinedTextField(
            value = email,
            onValueChange = { value ->
                email = value
                emailError = null
            },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag("email_field"),
            label = { Text(stringResource(R.string.flora_shell_sign_in_email_label)) },
            singleLine = true,
            isError = currentEmailError != null,
            supportingText = emailSupportingText,
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Email,
                imeAction = ImeAction.Next,
            ),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.PASSWORD_GAP)))

        val currentPasswordError = passwordError
        val passwordSupportingText: (@Composable () -> Unit)? = if (currentPasswordError != null) {
            {
                Text(
                    text = stringResource(currentPasswordError.messageRes()),
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        } else {
            null
        }
        OutlinedTextField(
            value = password,
            onValueChange = { value ->
                password = value
                passwordError = null
            },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag("password_field"),
            label = { Text(stringResource(R.string.flora_shell_sign_in_password_label)) },
            singleLine = true,
            isError = currentPasswordError != null,
            supportingText = passwordSupportingText,
            visualTransformation = if (passwordVisible) {
                VisualTransformation.None
            } else {
                PasswordVisualTransformation()
            },
            trailingIcon = {
                IconButton(onClick = { passwordVisible = !passwordVisible }) {
                    Icon(
                        imageVector = if (passwordVisible) {
                            ShellIcons.VisibilityOff
                        } else {
                            ShellIcons.Visibility
                        },
                        contentDescription = stringResource(
                            if (passwordVisible) {
                                R.string.flora_shell_sign_in_hide_password
                            } else {
                                R.string.flora_shell_sign_in_show_password
                            },
                        ),
                    )
                }
            },
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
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
                .testTag("submit_button"),
            enabled = !signingIn,
        ) {
            Text(
                stringResource(
                    if (signingIn) {
                        R.string.flora_shell_sign_in_submitting
                    } else {
                        R.string.flora_shell_sign_in_submit
                    },
                ),
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag("login_error"),
        ) {
            if (failure != null) {
                Text(
                    text = stringResource(failure.messageRes()),
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { liveRegion = LiveRegionMode.Polite },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                    textAlign = TextAlign.Start,
                )
            }
        }
    }
}

private fun ShellFieldError.messageRes(): Int = when (this) {
    ShellFieldError.EmailRequired -> R.string.flora_shell_error_email_required
    ShellFieldError.EmailInvalid -> R.string.flora_shell_error_email_invalid
    ShellFieldError.PasswordRequired -> R.string.flora_shell_error_password_required
}

private fun ShellAuthFailure.messageRes(): Int = when (this) {
    ShellAuthFailure.Rejected -> R.string.flora_shell_error_rejected
    ShellAuthFailure.Unavailable -> R.string.flora_shell_error_unavailable
}
