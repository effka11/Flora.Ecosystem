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
import androidx.compose.ui.text.input.KeyboardType
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellFieldError
import social.flora.mobile.shell.auth.validateCredentials
import social.flora.mobile.shell.chrome.FloraAuthErrorToast
import social.flora.mobile.shell.chrome.FloraAuthField
import social.flora.mobile.shell.chrome.FloraAuthFieldIcon
import social.flora.mobile.shell.chrome.FloraAuthFooterLinks
import social.flora.mobile.shell.chrome.FloraAuthLogo
import social.flora.mobile.shell.chrome.FloraAuthSubmitButton

/** Screen opened by the register footer link, mirroring `AuthFooterLinks variant="register"`. */
internal val REGISTER_FOOTER_TARGET: FloraShellScreen = FloraShellScreen.SignIn

/** Box ids of `design/layout/mobile/register.json` exposed as Compose test tags. */
internal object FloraShellRegisterTags {
    const val LOGO = "logo"
    const val EMAIL_FIELD = "email_field"
    const val PASSWORD_FIELD = "password_field"
    const val CONFIRM_PASSWORD_FIELD = "confirm_password_field"
    const val SUBMIT = "submit"
    const val FOOTER = "footer"
    const val ERROR = "error"
}

/** Failures the debug register form reports after local validation. */
internal enum class ShellRegisterError {
    PasswordMismatch,
    Unavailable,
}

/**
 * Validation outcome of [validateRegistration]. Field errors are attributed to
 * their inputs; [passwordMismatch] is the source `Пароли не совпадают` check.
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

/** First field-level validation failure; the source shows one error at a time. */
internal fun registerFieldError(validation: ShellRegisterValidation): ShellFieldError? =
    validation.emailError ?: validation.passwordError

internal fun registerFieldErrorMessageRes(error: ShellFieldError): Int = when (error) {
    ShellFieldError.EmailRequired -> R.string.flora_shell_register_error_email_required
    ShellFieldError.EmailInvalid -> R.string.flora_shell_register_error_email_invalid
    ShellFieldError.PasswordRequired -> R.string.flora_shell_register_error_password_required
}

internal fun registerErrorMessageRes(error: ShellRegisterError): Int = when (error) {
    ShellRegisterError.PasswordMismatch -> R.string.flora_shell_register_error_password_mismatch
    ShellRegisterError.Unavailable -> R.string.flora_shell_register_error_unavailable
}

/** A local field error wins over the submit outcome shown in the error toast. */
internal fun registerErrorRes(
    fieldError: ShellFieldError?,
    submitError: ShellRegisterError?,
): Int? = when {
    fieldError != null -> registerFieldErrorMessageRes(fieldError)
    submitError != null -> registerErrorMessageRes(submitError)
    else -> null
}

/** Source field glyphs: mail for Email, lock for both password fields. */
internal val REGISTER_EMAIL_ICON: FloraAuthFieldIcon = FloraAuthFieldIcon.Mail
internal val REGISTER_PASSWORD_ICON: FloraAuthFieldIcon = FloraAuthFieldIcon.Lock
internal val REGISTER_CONFIRM_PASSWORD_ICON: FloraAuthFieldIcon = FloraAuthFieldIcon.Lock

/** Declared boxes of `design/layout/mobile/register.json`, in fine cells. */
internal object FloraShellRegisterGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val LOGO_TOP = 28
    const val LOGO_HEIGHT = 13
    const val LOGO_GAP = LOGO_TOP - CONTENT_TOP

    const val FIELD_HEIGHT = 9

    const val EMAIL_TOP = 44
    const val EMAIL_GAP = EMAIL_TOP - (LOGO_TOP + LOGO_HEIGHT)

    const val PASSWORD_TOP = 56
    const val PASSWORD_GAP = PASSWORD_TOP - (EMAIL_TOP + FIELD_HEIGHT)

    const val CONFIRM_PASSWORD_TOP = 68
    const val CONFIRM_PASSWORD_GAP = CONFIRM_PASSWORD_TOP - (PASSWORD_TOP + FIELD_HEIGHT)

    const val PRE_SUBMIT_TOP = CONFIRM_PASSWORD_TOP + FIELD_HEIGHT
    const val SUBMIT_TOP = 84
    const val SUBMIT_HEIGHT = 10
    const val SUBMIT_GAP = SUBMIT_TOP - PRE_SUBMIT_TOP
    const val PRE_SUBMIT_HEIGHT = SUBMIT_GAP

    const val FOOTER_TOP = 98
    const val FOOTER_HEIGHT = 7
    const val FOOTER_GAP = FOOTER_TOP - (SUBMIT_TOP + SUBMIT_HEIGHT)

    const val ERROR_TOP = 130
    const val ERROR_HEIGHT = 12
    const val ERROR_GAP = ERROR_TOP - (FOOTER_TOP + FOOTER_HEIGHT)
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

    val errorRes = registerErrorRes(
        fieldError = emailError ?: passwordError,
        submitError = submitError,
    )
    val errorMessage = if (errorRes != null) stringResource(errorRes) else null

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
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LOGO_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LOGO_HEIGHT))
                .testTag(FloraShellRegisterTags.LOGO),
            contentAlignment = Alignment.Center,
        ) {
            FloraAuthLogo(modifier = Modifier.fillMaxWidth())
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMAIL_GAP)))

        FloraAuthField(
            value = email,
            onValueChange = { value ->
                email = value
                emailError = null
                submitError = null
            },
            placeholder = stringResource(R.string.flora_shell_register_email_label),
            icon = REGISTER_EMAIL_ICON,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag(FloraShellRegisterTags.EMAIL_FIELD),
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Email,
                imeAction = ImeAction.Next,
            ),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.PASSWORD_GAP)))

        FloraAuthField(
            value = password,
            onValueChange = { value ->
                password = value
                passwordError = null
                submitError = null
            },
            placeholder = stringResource(R.string.flora_shell_register_password_label),
            icon = REGISTER_PASSWORD_ICON,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag(FloraShellRegisterTags.PASSWORD_FIELD),
            password = true,
            passwordVisible = passwordVisible,
            onTogglePassword = { passwordVisible = !passwordVisible },
            showPasswordContentDescription =
                stringResource(R.string.flora_shell_register_show_password),
            hidePasswordContentDescription =
                stringResource(R.string.flora_shell_register_hide_password),
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
                imeAction = ImeAction.Next,
            ),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.CONFIRM_PASSWORD_GAP)))

        FloraAuthField(
            value = confirmPassword,
            onValueChange = { value ->
                confirmPassword = value
                submitError = null
            },
            placeholder = stringResource(R.string.flora_shell_register_confirm_password_label),
            icon = REGISTER_CONFIRM_PASSWORD_ICON,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag(FloraShellRegisterTags.CONFIRM_PASSWORD_FIELD),
            password = true,
            passwordVisible = false,
            onTogglePassword = null,
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { submit() }),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.PRE_SUBMIT_HEIGHT)))

        FloraAuthSubmitButton(
            label = stringResource(R.string.flora_shell_register_submit),
            onClick = { submit() },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SUBMIT_HEIGHT))
                .testTag(FloraShellRegisterTags.SUBMIT),
            enabled = true,
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.FOOTER_GAP)))

        FloraAuthFooterLinks(
            mutedText = stringResource(R.string.flora_shell_register_have_account),
            accentText = stringResource(R.string.flora_shell_register_sign_in),
            onAccentClick = onSignIn,
            onMutedClick = onSignIn,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FOOTER_HEIGHT))
                .testTag(FloraShellRegisterTags.FOOTER),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag(FloraShellRegisterTags.ERROR),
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
