package social.flora.mobile.shell

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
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
import androidx.compose.ui.Alignment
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
import androidx.compose.ui.text.style.TextDecoration
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellFieldError
import social.flora.mobile.shell.auth.validateCredentials

/** Screen opened by the register footer link, mirroring `AuthFooterLinks variant="register"`. */
internal val REGISTER_FOOTER_TARGET: FloraShellScreen = FloraShellScreen.SignIn

/** Failures the debug register form reports after local validation. */
internal enum class ShellRegisterError {
    PasswordMismatch,
    Unavailable,
}

/**
 * Validation outcome of [validateRegistration]. Field errors sit next to their
 * inputs; [passwordMismatch] is the source `Пароли не совпадают` check.
 */
internal data class ShellRegisterValidation(
    val emailError: ShellFieldError?,
    val passwordError: ShellFieldError?,
    val passwordMismatch: Boolean,
) {
    val hasErrors: Boolean
        get() = emailError != null || passwordError != null
}

/**
 * Validates the debug register form with the shared sign-in credential rules and
 * the source confirm-password rule. Field checks run first so their errors can
 * be attached to the inputs.
 */
internal fun validateRegistration(
    email: String,
    password: String,
    confirmPassword: String,
): ShellRegisterValidation {
    val credentials = validateCredentials(email = email, password = password)
    return ShellRegisterValidation(
        emailError = credentials.emailError,
        passwordError = credentials.passwordError,
        passwordMismatch = password != confirmPassword,
    )
}

/**
 * Error shown after a submit. A locally valid form ends in [ShellRegisterError.Unavailable]
 * because the shell has no register API before the DPoP token-binding gate.
 */
internal fun registerSubmitError(validation: ShellRegisterValidation): ShellRegisterError? = when {
    validation.hasErrors -> null
    validation.passwordMismatch -> ShellRegisterError.PasswordMismatch
    else -> ShellRegisterError.Unavailable
}

/** Declared boxes of `design/layout/mobile/register.json`, in fine cells. */
internal object FloraShellRegisterGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val FIELD_HEIGHT = 15

    const val EMAIL_TOP = 22
    const val EMAIL_GAP = EMAIL_TOP - CONTENT_TOP

    const val PASSWORD_TOP = 40
    const val PASSWORD_GAP = PASSWORD_TOP - (EMAIL_TOP + FIELD_HEIGHT)

    const val CONFIRM_PASSWORD_TOP = 58
    const val CONFIRM_PASSWORD_GAP = CONFIRM_PASSWORD_TOP - (PASSWORD_TOP + FIELD_HEIGHT)

    const val SUBMIT_TOP = 76
    const val SUBMIT_HEIGHT = 12
    const val SUBMIT_GAP = SUBMIT_TOP - (CONFIRM_PASSWORD_TOP + FIELD_HEIGHT)

    const val ERROR_TOP = 91
    const val ERROR_HEIGHT = 12
    const val ERROR_GAP = ERROR_TOP - (SUBMIT_TOP + SUBMIT_HEIGHT)

    const val FOOTER_TOP = 108
    const val FOOTER_HEIGHT = 12
    const val FOOTER_GAP = FOOTER_TOP - (ERROR_TOP + ERROR_HEIGHT)
}

/**
 * Debug `register` surface (source: `apps/mobile/app/(auth)/register.tsx`, which
 * redirects to the login screen with `panel=register`, so the visible form is
 * `AuthFlow` in register mode).
 *
 * Geometry is the declared trellis surface `design/layout/mobile/register.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id. Validation is local
 * and synchronous; a valid form ends in the source generic unavailable state
 * because the register API is not connected to the debug shell before the DPoP
 * token-binding gate closes.
 */
@Composable
internal fun RegisterScreen(modifier: Modifier, onSignIn: () -> Unit) {
    var email by rememberSaveable { mutableStateOf("") }
    var password by rememberSaveable { mutableStateOf("") }
    var confirmPassword by rememberSaveable { mutableStateOf("") }
    var passwordVisible by rememberSaveable { mutableStateOf(false) }
    var emailError by remember { mutableStateOf<ShellFieldError?>(null) }
    var passwordError by remember { mutableStateOf<ShellFieldError?>(null) }
    var submitError by remember { mutableStateOf<ShellRegisterError?>(null) }

    val boxes = FloraShellRegisterGrid

    fun submit() {
        val validation = validateRegistration(
            email = email,
            password = password,
            confirmPassword = confirmPassword,
        )
        emailError = validation.emailError
        passwordError = validation.passwordError
        submitError = registerSubmitError(validation)
    }

    Column(
        modifier = modifier
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(
                start = FloraShellGrid.cells(boxes.INSET_LEFT),
                end = FloraShellGrid.cells(boxes.INSET_RIGHT),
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
                submitError = null
            },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag("email_field"),
            label = { Text(stringResource(R.string.flora_shell_register_email_label)) },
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
                submitError = null
            },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag("password_field"),
            label = { Text(stringResource(R.string.flora_shell_register_password_label)) },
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
                                R.string.flora_shell_register_hide_password
                            } else {
                                R.string.flora_shell_register_show_password
                            },
                        ),
                    )
                }
            },
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
                imeAction = ImeAction.Next,
            ),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.CONFIRM_PASSWORD_GAP)))

        OutlinedTextField(
            value = confirmPassword,
            onValueChange = { value ->
                confirmPassword = value
                submitError = null
            },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag("confirm_password_field"),
            label = {
                Text(stringResource(R.string.flora_shell_register_confirm_password_label))
            },
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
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
                .testTag("submit"),
        ) {
            Text(stringResource(R.string.flora_shell_register_submit))
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag("error"),
        ) {
            val currentError = submitError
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

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.FOOTER_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FOOTER_HEIGHT))
                .testTag("footer")
                .clickable(onClick = onSignIn),
            contentAlignment = Alignment.Center,
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(FloraShellGrid.cells(1)),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(R.string.flora_shell_register_have_account),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.secondary,
                )
                Text(
                    text = "\u2192",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.secondary,
                )
                Text(
                    text = stringResource(R.string.flora_shell_register_sign_in),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.primary,
                    textDecoration = TextDecoration.Underline,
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

private fun ShellRegisterError.messageRes(): Int = when (this) {
    ShellRegisterError.PasswordMismatch -> R.string.flora_shell_register_error_password_mismatch
    ShellRegisterError.Unavailable -> R.string.flora_shell_register_error_unavailable
}
