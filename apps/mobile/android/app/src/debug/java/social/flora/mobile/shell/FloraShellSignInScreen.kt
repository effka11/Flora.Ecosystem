package social.flora.mobile.shell

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellAuthFailure
import social.flora.mobile.shell.auth.ShellFieldError
import social.flora.mobile.shell.auth.ShellSessionState
import social.flora.mobile.shell.auth.ShellValidation
import social.flora.mobile.shell.auth.validateCredentials
import social.flora.mobile.shell.chrome.FloraAuthErrorToast
import social.flora.mobile.shell.chrome.FloraAuthField
import social.flora.mobile.shell.chrome.FloraAuthFieldIcon
import social.flora.mobile.shell.chrome.FloraAuthFooterLinks
import social.flora.mobile.shell.chrome.FloraAuthLogo
import social.flora.mobile.shell.chrome.FloraAuthSubmitButton
import social.flora.mobile.shell.chrome.FloraChrome

/** Box ids of `design/layout/mobile/login.json` exposed as Compose test tags. */
internal object FloraShellSignInTags {
    const val LOGO = "logo"
    const val EMAIL_FIELD = "email_field"
    const val PASSWORD_FIELD = "password_field"
    const val SUBMIT_BUTTON = "submit_button"
    const val FOOTER = "footer"
    const val LOGIN_ERROR = "login_error"
}

/** First field-level validation failure; the source shows one error at a time. */
internal fun signInFieldError(validation: ShellValidation): ShellFieldError? =
    validation.emailError ?: validation.passwordError

internal fun signInFieldErrorMessageRes(error: ShellFieldError): Int = when (error) {
    ShellFieldError.EmailRequired -> R.string.flora_shell_login_error_email_required
    ShellFieldError.EmailInvalid -> R.string.flora_shell_login_error_email_invalid
    ShellFieldError.PasswordRequired -> R.string.flora_shell_login_error_password_required
}

internal fun signInFailureMessageRes(failure: ShellAuthFailure): Int = when (failure) {
    ShellAuthFailure.Rejected -> R.string.flora_shell_login_error_rejected
    ShellAuthFailure.Unavailable -> R.string.flora_shell_login_error_unavailable
}

/** Local validation error wins over the session failure shown in the toast. */
internal fun signInErrorRes(
    localError: ShellFieldError?,
    failure: ShellAuthFailure?,
): Int? = when {
    localError != null -> signInFieldErrorMessageRes(localError)
    failure != null -> signInFailureMessageRes(failure)
    else -> null
}

/**
 * Debug `login` surface (source: `apps/mobile/app/(auth)/login.tsx`,
 * `components/auth/auth_flow.tsx` and `components/auth`).
 *
 * Geometry is the declared trellis surface `design/layout/mobile/login.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id. Validation is local
 * and synchronous; the submit goes through the session controller, which
 * currently ends in `Unavailable`.
 */
@Composable
internal fun SignInScreen(
    modifier: Modifier,
    session: ShellSessionState,
    onSubmit: (email: String, password: String) -> Unit,
    onCreate: () -> Unit,
) {
    var email by rememberSaveable { mutableStateOf("") }
    var password by rememberSaveable { mutableStateOf("") }
    var passwordVisible by rememberSaveable { mutableStateOf(false) }
    var localError by remember { mutableStateOf<ShellFieldError?>(null) }

    val signingIn = session is ShellSessionState.SigningIn
    val failure = (session as? ShellSessionState.Failed)?.reason
    val boxes = FloraShellGrid.SignIn

    fun submit() {
        val validation = validateCredentials(email = email, password = password)
        val firstError = signInFieldError(validation)
        localError = firstError
        if (firstError == null) {
            onSubmit(email.trim(), password)
        }
    }

    val errorRes = signInErrorRes(localError = localError, failure = failure)
    val errorMessage = if (errorRes != null) stringResource(errorRes) else null
    val forgotDescription =
        stringResource(R.string.flora_shell_login_forgot_password_description)
    val forgotInteraction = remember { MutableInteractionSource() }

    Column(
        modifier = modifier
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(
                start = FloraShellGrid.cells(boxes.FIELD_LEFT),
                end = FloraShellGrid.cells(boxes.FIELD_RIGHT_INSET),
            ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LOGO_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LOGO_HEIGHT))
                .testTag(FloraShellSignInTags.LOGO),
            contentAlignment = Alignment.Center,
        ) {
            FloraAuthLogo(modifier = Modifier.fillMaxWidth())
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMAIL_GAP)))

        FloraAuthField(
            value = email,
            onValueChange = { value ->
                email = value
                localError = null
            },
            placeholder = stringResource(R.string.flora_shell_login_email),
            icon = FloraAuthFieldIcon.Mail,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag(FloraShellSignInTags.EMAIL_FIELD),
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
                localError = null
            },
            placeholder = stringResource(R.string.flora_shell_login_password),
            icon = FloraAuthFieldIcon.Lock,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FIELD_HEIGHT))
                .testTag(FloraShellSignInTags.PASSWORD_FIELD),
            password = true,
            passwordVisible = passwordVisible,
            onTogglePassword = { passwordVisible = !passwordVisible },
            showPasswordContentDescription =
                stringResource(R.string.flora_shell_login_show_password),
            hidePasswordContentDescription =
                stringResource(R.string.flora_shell_login_hide_password),
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { submit() }),
        )

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.PRE_SUBMIT_HEIGHT)),
            contentAlignment = Alignment.TopEnd,
        ) {
            Box(
                modifier = Modifier
                    .clickable(
                        interactionSource = forgotInteraction,
                        indication = null,
                        role = Role.Button,
                        onClick = {},
                    )
                    .semantics { contentDescription = forgotDescription }
                    .padding(end = 10.dp),
            ) {
                Text(
                    text = stringResource(R.string.flora_shell_login_forgot_password),
                    color = FloraChrome.Colors.Gray,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = 0.4.sp,
                    lineHeight = 18.sp,
                )
            }
        }

        FloraAuthSubmitButton(
            label = stringResource(R.string.flora_shell_login_submit),
            onClick = { submit() },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SUBMIT_HEIGHT))
                .testTag(FloraShellSignInTags.SUBMIT_BUTTON),
            loading = signingIn,
            enabled = !signingIn,
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.FOOTER_GAP)))

        FloraAuthFooterLinks(
            mutedText = stringResource(R.string.flora_shell_login_no_account),
            accentText = stringResource(R.string.flora_shell_login_create),
            onAccentClick = onCreate,
            onMutedClick = onCreate,
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FOOTER_HEIGHT))
                .testTag(FloraShellSignInTags.FOOTER),
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag(FloraShellSignInTags.LOGIN_ERROR),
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
