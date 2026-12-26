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
 * Native register surface: email + password + confirmation, then the email
 * verification code step. Mirrors the RN `AuthFlow` register and verify panels
 * (including their footer variants). Passwords and codes stay in memory-only
 * state.
 */
@Composable
fun RegisterScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current
    val sessionState by runtime.sessionStore.state.collectAsState()

    var mode by rememberSaveable { mutableStateOf(RegisterMode.REGISTER) }
    var email by rememberSaveable { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var confirmPassword by remember { mutableStateOf("") }
    var verificationCode by remember { mutableStateOf("") }
    var showPassword by remember { mutableStateOf(false) }
    var errorKey by rememberSaveable { mutableStateOf<String?>(null) }
    var devVerificationHint by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var blockedLocally by remember { mutableStateOf(false) }

    fun clearSecrets() {
        password = ""
        confirmPassword = ""
        verificationCode = ""
        devVerificationHint = null
    }

    fun applyStep(step: RegisterStepResult) {
        when (step) {
            is RegisterStepResult.Continue -> {
                mode = step.mode
                errorKey = step.messageKey
            }

            is RegisterStepResult.Failed -> {
                errorKey = step.errorKey
                if (step.mode != null) mode = step.mode
            }

            RegisterStepResult.Authenticated -> {
                clearSecrets()
                focusManager.clearFocus()
                runtime.navigator.navigate(FloraRoute(FloraSurface.FEED), replace = true)
            }

            RegisterStepResult.TwoFactorRequired -> {
                clearSecrets()
                focusManager.clearFocus()
                runtime.navigator.navigate(FloraRoute(FloraSurface.LOGIN), replace = true)
            }

            RegisterStepResult.AccountBlocked -> {
                clearSecrets()
                blockedLocally = true
            }

            RegisterStepResult.UpgradeRequired -> {
                clearSecrets()
                runtime.navigator.navigate(FloraRoute(FloraSurface.UPGRADE_REQUIRED), replace = true)
            }
        }
    }

    fun leaveToLogin() {
        if (busy) return
        errorKey = null
        focusManager.clearFocus()
        runtime.clearPendingV2AccountPassword()
        val pendingVerification = mode == RegisterMode.VERIFY
        val targetEmail = email.trim()
        busy = true
        scope.launch {
            if (pendingVerification && targetEmail.isNotEmpty()) {
                runCatching { runtime.sessionStore.registerCancel(targetEmail) }
            }
            busy = false
            clearSecrets()
            mode = RegisterMode.REGISTER
            runtime.navigator.navigate(FloraRoute(FloraSurface.LOGIN), replace = true)
        }
    }

    fun restartRegistration() {
        if (busy) return
        errorKey = null
        focusManager.clearFocus()
        val pendingVerification = mode == RegisterMode.VERIFY
        val targetEmail = email.trim()
        busy = true
        scope.launch {
            if (pendingVerification && targetEmail.isNotEmpty()) {
                runCatching { runtime.sessionStore.registerCancel(targetEmail) }
            }
            busy = false
            verificationCode = ""
            devVerificationHint = null
            mode = RegisterMode.REGISTER
        }
    }

    fun submit() {
        if (busy) return
        when (mode) {
            RegisterMode.REGISTER -> {
                val issue = validateRegister(email, password, confirmPassword)
                if (issue != null) {
                    errorKey = issue.messageKey
                    return
                }
                errorKey = null
                focusManager.clearFocus()
                busy = true
                val targetEmail = email.trim()
                val secret = password
                // The session flip replaces this screen and cancels its composition scope
                // before the request continuation may resume, so commit the v2 password
                // handoff synchronously before the auth call.
                runtime.rememberV2AccountPassword(secret)
                DevVerificationCodes.clearRegister()
                scope.launch {
                    val step = registerStepResult(
                        runtime.sessionStore.register(targetEmail, secret),
                    )
                    if (step is RegisterStepResult.Failed ||
                        step is RegisterStepResult.AccountBlocked ||
                        step is RegisterStepResult.UpgradeRequired
                    ) {
                        runtime.clearPendingV2AccountPassword()
                    }
                    busy = false
                    if (step is RegisterStepResult.Continue) {
                        val devCode = DevVerificationCodes.takeRegister()
                        devVerificationHint = devCode
                        verificationCode = devCode.orEmpty()
                        confirmPassword = ""
                    }
                    applyStep(step)
                }
            }

            RegisterMode.VERIFY -> {
                val issue = validateCode(verificationCode)
                if (issue != null) {
                    errorKey = issue.messageKey
                    return
                }
                errorKey = null
                focusManager.clearFocus()
                busy = true
                val targetEmail = email.trim()
                val code = verificationCode.trim()
                val secret = password
                runtime.rememberV2AccountPassword(secret)
                scope.launch {
                    val step = registerVerifyStepResult(
                        runtime.sessionStore.registerVerify(targetEmail, code),
                    )
                    if (step is RegisterStepResult.Failed ||
                        step is RegisterStepResult.AccountBlocked ||
                        step is RegisterStepResult.UpgradeRequired
                    ) {
                        runtime.clearPendingV2AccountPassword()
                    }
                    busy = false
                    applyStep(step)
                }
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
                mode = RegisterMode.REGISTER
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

            FloraSessionState.UpgradeRequired -> {
                clearSecrets()
                runtime.navigator.navigate(FloraRoute(FloraSurface.UPGRADE_REQUIRED), replace = true)
            }

            else -> Unit
        }
    }

    BackHandler(enabled = mode == RegisterMode.VERIFY) {
        if (!busy) restartRegistration()
    }

    val errorMessage = errorKey?.let { strings.get(it) }
    val verifying = mode == RegisterMode.VERIFY

    AuthScreenScaffold(
        surface = FloraSurface.REGISTER,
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
                    AuthField(
                        icon = AuthIcon.MAIL,
                        placeholder = strings.get("mobile.auth.field.email"),
                        value = email,
                        onValueChange = {
                            if (!busy && mode == RegisterMode.REGISTER) email = it
                        },
                        editable = !busy && mode == RegisterMode.REGISTER,
                        whiteTheme = verifying,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email),
                        imeAction = ImeAction.Next,
                        keyboardActions = KeyboardActions(
                            onNext = { focusManager.moveFocus(FocusDirection.Down) },
                        ),
                        testTag = "email_field_input",
                    )

                    if (mode == RegisterMode.REGISTER) {
                        AuthField(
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

                        AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.confirm_password"),
                            value = confirmPassword,
                            onValueChange = { if (!busy) confirmPassword = it },
                            editable = !busy,
                            isPassword = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            imeAction = ImeAction.Done,
                            keyboardActions = KeyboardActions(onDone = { submit() }),
                            testTag = "confirm_password_field_input",
                        )
                    } else {
                        AuthField(
                            icon = AuthIcon.LOCK,
                            placeholder = strings.get("mobile.auth.field.email_code"),
                            value = verificationCode,
                            onValueChange = { if (!busy) verificationCode = it },
                            editable = !busy,
                            whiteTheme = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            imeAction = ImeAction.Done,
                            keyboardActions = KeyboardActions(onDone = { submit() }),
                            testTag = "password_field_input",
                        )
                    }

                    if (verifying && !devVerificationHint.isNullOrEmpty()) {
                        AuthDevHint(
                            text = strings.format(
                                "mobile.auth.dev_hint",
                                "code" to devVerificationHint.orEmpty(),
                            ),
                            strongText = devVerificationHint,
                        )
                    }

                    AuthPreSubmitSlot()

                    AuthSubmitButton(
                        label = strings.get(
                            if (verifying) "mobile.auth.verify.submit" else "mobile.auth.register.submit",
                        ),
                        loading = busy,
                        whiteTheme = verifying,
                        onClick = { submit() },
                    )
                }

                if (verifying) {
                    AuthFooterLinks(
                        variant = AuthFooterVariant.VERIFY,
                        enabled = !busy,
                        onWrongEmail = { restartRegistration() },
                        onLogin = { leaveToLogin() },
                    )
                } else {
                    AuthFooterLinks(
                        variant = AuthFooterVariant.REGISTER,
                        enabled = !busy,
                        onLogin = { leaveToLogin() },
                    )
                }
            }
        }
    }
}
