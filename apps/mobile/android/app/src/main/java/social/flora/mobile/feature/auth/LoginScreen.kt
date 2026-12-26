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
import androidx.compose.runtime.collectAsState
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
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.flora.ffi.FloraSessionState
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.mobile.app.FloraRuntime
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

/**
 * Native login surface: identifier + password, TOTP challenge, password reset
 * steps and the account-blocked wall. Passwords and codes live in memory-only
 * `remember` state; only the step and identifier are saveable.
 *
 * The visual layer mirrors the RN `components/auth` package (flex geometry,
 * Ionicons, underlined fields, outlined submit pill, floating error toast and
 * bottom busy scrim).
 */
@Composable
fun LoginScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current
    val sessionState by runtime.sessionStore.state.collectAsState()

    var mode by rememberSaveable { mutableStateOf(LoginMode.LOGIN) }
    var email by rememberSaveable { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var twoFactorCode by remember { mutableStateOf("") }
    var resetCode by remember { mutableStateOf("") }
    var newPassword by remember { mutableStateOf("") }
    var confirmNewPassword by remember { mutableStateOf("") }
    var showPassword by remember { mutableStateOf(false) }
    var errorKey by rememberSaveable { mutableStateOf<String?>(null) }
    var devVerificationHint by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var blockedLocally by remember { mutableStateOf(false) }

    fun clearSecrets() {
        password = ""
        twoFactorCode = ""
        resetCode = ""
        newPassword = ""
        confirmNewPassword = ""
        devVerificationHint = null
    }

    fun clearResetSecrets() {
        resetCode = ""
        newPassword = ""
        confirmNewPassword = ""
        devVerificationHint = null
    }

    fun applyStep(step: LoginStepResult) {
        when (step) {
            is LoginStepResult.Continue -> {
                if (step.mode == LoginMode.TWO_FACTOR) twoFactorCode = ""
                mode = step.mode
                errorKey = step.messageKey
                if (step.mode != LoginMode.RESET_CODE) devVerificationHint = null
            }

            is LoginStepResult.Failed -> {
                val target = step.mode
                if (target == LoginMode.RESET_EMAIL) clearResetSecrets()
                errorKey = step.errorKey
                if (target != null) mode = target
            }

            LoginStepResult.Authenticated -> {
                clearSecrets()
                focusManager.clearFocus()
                runtime.navigator.navigate(FloraRoute(FloraSurface.FEED), replace = true)
            }

            LoginStepResult.AccountBlocked -> {
                clearSecrets()
                blockedLocally = true
            }

            LoginStepResult.UpgradeRequired -> {
                clearSecrets()
                runtime.navigator.navigate(FloraRoute(FloraSurface.UPGRADE_REQUIRED), replace = true)
            }

            LoginStepResult.NeedsPassword -> Unit
        }
    }

    fun startReset() {
        if (busy) return
        errorKey = null
        devVerificationHint = null
        mode = LoginMode.RESET_EMAIL
    }

    fun goRegister() {
        if (busy) return
        errorKey = null
        focusManager.clearFocus()
        runtime.navigator.navigate(FloraRoute(FloraSurface.REGISTER))
    }

    fun goLogin() {
        if (busy) return
        errorKey = null
        focusManager.clearFocus()
        clearSecrets()
        runtime.clearPendingV2AccountPassword()
        mode = LoginMode.LOGIN
    }

    fun resendResetCode() {
        if (busy) return
        errorKey = null
        focusManager.clearFocus()
        busy = true
        val targetEmail = email.trim()
        DevVerificationCodes.clearPasswordReset()
        scope.launch {
            val step = resetResendStepResult(runtime.sessionStore.passwordResetStart(targetEmail))
            busy = false
            if (step is LoginStepResult.Continue) {
                val devCode = DevVerificationCodes.takePasswordReset()
                devVerificationHint = devCode
                resetCode = devCode.orEmpty()
                errorKey = null
            } else {
                devVerificationHint = null
                applyStep(step)
            }
        }
    }

    fun submit() {
        if (busy) return
        when (mode) {
            LoginMode.LOGIN -> {
                val issue = validateLogin(email, password)
                if (issue != null) {
                    errorKey = issue.messageKey
                    return
                }
                errorKey = null
                focusManager.clearFocus()
                busy = true
                val identifier = email.trim()
                val secret = password
                // The session flip replaces this screen and cancels its composition scope
                // before the request continuation may resume, so commit the v2 password
                // handoff synchronously before the auth call.
                runtime.rememberV2AccountPassword(secret)
                scope.launch {
                    val step = signInStepResult(runtime.sessionStore.signIn(identifier, secret))
                    if (step is LoginStepResult.Failed ||
                        step is LoginStepResult.AccountBlocked ||
                        step is LoginStepResult.UpgradeRequired
                    ) {
                        runtime.clearPendingV2AccountPassword()
                    }
                    busy = false
                    applyStep(step)
                }
            }

            LoginMode.TWO_FACTOR -> {
                val issue = validateCode(twoFactorCode)
                if (issue != null) {
                    errorKey = issue.messageKey
                    return
                }
                errorKey = null
                focusManager.clearFocus()
                busy = true
                val code = twoFactorCode.trim()
                val secret = password
                runtime.rememberV2AccountPassword(secret)
                scope.launch {
                    val first = twoFactorCodeStepResult(
                        outcome = runtime.sessionStore.twoFactorCode(code),
                        hasPassword = secret.isNotEmpty(),
                    )
                    val step = if (first is LoginStepResult.NeedsPassword) {
                        val recheck = twoFactorPasswordStepResult(
                            runtime.sessionStore.twoFactorPassword(secret),
                        )
                        if (recheck is LoginStepResult.Continue &&
                            recheck.mode == LoginMode.TWO_FACTOR
                        ) {
                            twoFactorCodeStepResult(
                                outcome = runtime.sessionStore.twoFactorCode(code),
                                hasPassword = false,
                            )
                        } else {
                            recheck
                        }
                    } else {
                        first
                    }
                    if (step is LoginStepResult.Failed ||
                        step is LoginStepResult.AccountBlocked ||
                        step is LoginStepResult.UpgradeRequired
                    ) {
                        runtime.clearPendingV2AccountPassword()
                    }
                    busy = false
                    applyStep(step)
                }
            }

            LoginMode.RESET_EMAIL -> {
                val issue = validateEmail(email)
                if (issue != null) {
                    errorKey = issue.messageKey
                    return
                }
                errorKey = null
                focusManager.clearFocus()
                busy = true
                val targetEmail = email.trim()
                DevVerificationCodes.clearPasswordReset()
                scope.launch {
                    val step = resetStartStepResult(
                        runtime.sessionStore.passwordResetStart(targetEmail),
                    )
                    busy = false
                    if (step is LoginStepResult.Continue) {
                        val devCode = DevVerificationCodes.takePasswordReset()
                        devVerificationHint = devCode
                        resetCode = devCode.orEmpty()
                    }
                    applyStep(step)
                }
            }

            LoginMode.RESET_CODE -> {
                val issue = validateCode(resetCode)
                if (issue != null) {
                    errorKey = issue.messageKey
                    return
                }
                errorKey = null
                focusManager.clearFocus()
                busy = true
                val targetEmail = email.trim()
                val code = resetCode.trim()
                scope.launch {
                    val step = resetVerifyStepResult(
                        runtime.sessionStore.passwordResetVerify(targetEmail, code),
                    )
                    busy = false
                    applyStep(step)
                }
            }

            LoginMode.RESET_PASSWORD -> {
                val issue = validateResetPassword(newPassword, confirmNewPassword)
                if (issue != null) {
                    errorKey = issue.messageKey
                    return
                }
                errorKey = null
                focusManager.clearFocus()
                busy = true
                val targetEmail = email.trim()
                val secret = newPassword
                scope.launch {
                    val step = resetCompleteStepResult(
                        runtime.sessionStore.passwordResetComplete(targetEmail, secret),
                    )
                    busy = false
                    if (step is LoginStepResult.Continue) clearResetSecrets()
                    applyStep(step)
                }
            }

            LoginMode.RESET_SUCCESS -> {
                errorKey = null
                clearResetSecrets()
                mode = LoginMode.LOGIN
            }
        }
    }

    val blockedState = sessionState as? FloraSessionState.Blocked
    if (blockedState != null || blockedLocally) {
        AccountBlockedWall(
            runtime = runtime,
            state = blockedState ?: FloraSessionState.Blocked(),
            onLoggedOut = {
                blockedLocally = false
                errorKey = null
                clearSecrets()
                mode = LoginMode.LOGIN
            },
        )
        return
    }

    LaunchedEffect(sessionState) {
        when (val state = sessionState) {
            is FloraSessionState.Authenticated -> {
                clearSecrets()
                focusManager.clearFocus()
                runtime.navigator.navigate(FloraRoute(FloraSurface.FEED), replace = true)
            }

            is FloraSessionState.TwoFactorPending -> {
                if (mode == LoginMode.LOGIN) {
                    mode = LoginMode.TWO_FACTOR
                    errorKey = "mobile.auth.error.two_factor_required"
                }
            }

            FloraSessionState.UpgradeRequired -> {
                clearSecrets()
                runtime.navigator.navigate(FloraRoute(FloraSurface.UPGRADE_REQUIRED), replace = true)
            }

            else -> Unit
        }
    }

    BackHandler(enabled = mode != LoginMode.LOGIN) {
        if (busy) return@BackHandler
        val next = loginBackMode(mode) ?: return@BackHandler
        errorKey = null
        when (mode) {
            LoginMode.TWO_FACTOR -> twoFactorCode = ""
            LoginMode.RESET_CODE -> {
                resetCode = ""
                devVerificationHint = null
            }
            LoginMode.RESET_PASSWORD -> {
                newPassword = ""
                confirmNewPassword = ""
            }

            LoginMode.RESET_SUCCESS -> clearResetSecrets()
            else -> Unit
        }
        mode = next
    }

    val errorMessage = errorKey?.let { strings.get(it) }
    val whiteTheme = mode == LoginMode.RESET_CODE

    AuthScreenScaffold(
        surface = FloraSurface.LOGIN,
        modifier = Modifier.fillMaxSize(),
    ) {
        AuthScreenLayout(
            loading = busy,
            error = errorMessage,
            onErrorDismiss = { errorKey = null },
        ) {
            AuthFlowPanel {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    when (mode) {
                        LoginMode.LOGIN, LoginMode.TWO_FACTOR, LoginMode.RESET_EMAIL -> AuthField(
                            icon = AuthIcon.MAIL,
                            placeholder = strings.get("mobile.auth.field.email"),
                            value = email,
                            onValueChange = { if (!busy) email = it },
                            editable = !busy,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email),
                            imeAction = ImeAction.Next,
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            testTag = "email_field_input",
                        )

                        LoginMode.RESET_CODE -> AuthField(
                            icon = AuthIcon.MAIL,
                            placeholder = strings.get("mobile.auth.field.email"),
                            value = email,
                            onValueChange = {},
                            whiteTheme = true,
                            editable = false,
                            testTag = "email_field_input",
                        )

                        LoginMode.RESET_PASSWORD -> AuthField(
                            icon = AuthIcon.MAIL,
                            placeholder = strings.get("mobile.auth.field.email"),
                            value = email,
                            onValueChange = {},
                            editable = false,
                            testTag = "email_field_input",
                        )

                        LoginMode.RESET_SUCCESS -> Unit
                    }

                    when (mode) {
                        LoginMode.LOGIN -> AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.password"),
                            value = password,
                            onValueChange = { if (!busy) password = it },
                            editable = !busy,
                            isPassword = true,
                            showPasswordToggle = true,
                            secureVisible = showPassword,
                            onToggleSecure = { showPassword = !showPassword },
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            imeAction = ImeAction.Done,
                            keyboardActions = KeyboardActions(onDone = { submit() }),
                            testTag = "password_field_input",
                        )

                        LoginMode.TWO_FACTOR -> AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.password"),
                            value = password,
                            onValueChange = { if (!busy) password = it },
                            editable = !busy,
                            isPassword = true,
                            showPasswordToggle = true,
                            secureVisible = showPassword,
                            onToggleSecure = { showPassword = !showPassword },
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            imeAction = ImeAction.Next,
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            testTag = "password_field_input",
                        )

                        LoginMode.RESET_CODE -> AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.email_code"),
                            value = resetCode,
                            onValueChange = { if (!busy) resetCode = it },
                            editable = !busy,
                            whiteTheme = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            imeAction = ImeAction.Done,
                            keyboardActions = KeyboardActions(onDone = { submit() }),
                            testTag = "password_field_input",
                        )

                        LoginMode.RESET_PASSWORD -> AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.new_password"),
                            value = newPassword,
                            onValueChange = { if (!busy) newPassword = it },
                            editable = !busy,
                            isPassword = true,
                            showPasswordToggle = true,
                            secureVisible = showPassword,
                            onToggleSecure = { showPassword = !showPassword },
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            imeAction = ImeAction.Next,
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            testTag = "password_field_input",
                        )

                        LoginMode.RESET_EMAIL, LoginMode.RESET_SUCCESS -> Unit
                    }

                    if (mode == LoginMode.RESET_PASSWORD) {
                        AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.confirm_password"),
                            value = confirmNewPassword,
                            onValueChange = { if (!busy) confirmNewPassword = it },
                            editable = !busy,
                            isPassword = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            imeAction = ImeAction.Done,
                            keyboardActions = KeyboardActions(onDone = { submit() }),
                            testTag = "confirm_password_field_input",
                        )
                    }

                    if (mode == LoginMode.TWO_FACTOR) {
                        AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.two_factor_code"),
                            value = twoFactorCode,
                            onValueChange = { if (!busy) twoFactorCode = it },
                            editable = !busy,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            imeAction = ImeAction.Done,
                            keyboardActions = KeyboardActions(onDone = { submit() }),
                            testTag = "two_factor_code",
                        )
                    }

                    if (mode == LoginMode.RESET_SUCCESS) {
                        AuthDevHint(
                            text = strings.get("mobile.auth.reset.success"),
                        )
                    }

                    if (mode == LoginMode.RESET_CODE && !devVerificationHint.isNullOrEmpty()) {
                        AuthDevHint(
                            text = strings.format(
                                "mobile.auth.dev_hint",
                                "code" to devVerificationHint.orEmpty(),
                            ),
                            strongText = devVerificationHint,
                        )
                    }

                    if (mode == LoginMode.LOGIN) {
                        AuthForgotPasswordLink(
                            text = strings.get("mobile.auth.action.forgot_password"),
                            onClick = { startReset() },
                            enabled = !busy,
                        )
                    } else {
                        AuthPreSubmitSlot()
                    }

                    AuthSubmitButton(
                        label = strings.get(
                            when (mode) {
                                LoginMode.LOGIN -> "mobile.auth.login.submit"
                                LoginMode.TWO_FACTOR -> "mobile.auth.verify.submit"
                                LoginMode.RESET_EMAIL -> "mobile.common.send"
                                LoginMode.RESET_CODE -> "mobile.auth.verify.submit"
                                LoginMode.RESET_PASSWORD -> "mobile.auth.reset.submit"
                                LoginMode.RESET_SUCCESS -> "mobile.auth.login.submit"
                            },
                        ),
                        loading = busy,
                        whiteTheme = whiteTheme,
                        onClick = { submit() },
                    )
                }

                when (mode) {
                    LoginMode.LOGIN, LoginMode.TWO_FACTOR -> AuthFooterLinks(
                        variant = AuthFooterVariant.LOGIN,
                        enabled = !busy,
                        onCreate = { goRegister() },
                    )

                    LoginMode.RESET_EMAIL -> AuthFooterLinks(
                        variant = AuthFooterVariant.RESET_EMAIL,
                        enabled = !busy,
                        onLogin = { goLogin() },
                    )

                    LoginMode.RESET_CODE -> AuthFooterLinks(
                        variant = AuthFooterVariant.RESET_CODE,
                        enabled = !busy,
                        onResend = { resendResetCode() },
                        onChangeEmail = {
                            if (!busy) {
                                errorKey = null
                                resetCode = ""
                                devVerificationHint = null
                                mode = LoginMode.RESET_EMAIL
                            }
                        },
                    )

                    LoginMode.RESET_PASSWORD -> AuthFooterLinks(
                        variant = AuthFooterVariant.RESET_PASSWORD,
                        enabled = !busy,
                        onRestart = {
                            if (!busy) {
                                errorKey = null
                                clearResetSecrets()
                                mode = LoginMode.RESET_EMAIL
                            }
                        },
                    )

                    LoginMode.RESET_SUCCESS -> AuthFooterLinks(
                        variant = AuthFooterVariant.RESET_SUCCESS,
                        enabled = !busy,
                        onLogin = { goLogin() },
                    )
                }
            }
        }
    }
}
