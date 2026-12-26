package social.flora.mobile.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

private enum class EmailChangeStep { FORM, CONFIRM }

/**
 * RN `SecuritySettingsTab`: login data (email/phone/password change) and the
 * account deletion section. Fixtures keep all actions local; the real path
 * uses [SettingsApi].
 */
@Composable
internal fun SettingsSecurityContent(
    strings: FloraStrings,
    me: SettingsMe,
    status: SettingsSecurityStatus,
    listPaddingBottom: Dp,
    fixtureMode: Boolean,
    api: SettingsApi,
    onMeUpdated: (SettingsMe) -> Unit,
    onAccountDeleted: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scope = rememberCoroutineScope()
    val scrollState = rememberScrollState()

    val savedEmail = me.email.trim()
    val savedPhone = me.phone.trim()

    var emailVerified by remember(status) { mutableStateOf(status.emailVerified) }
    var phoneVerified by remember(status) { mutableStateOf(status.phoneVerified) }

    var emailDraft by remember { mutableStateOf(savedEmail) }
    var emailStep by remember { mutableStateOf(EmailChangeStep.FORM) }
    var emailPassword by remember { mutableStateOf("") }
    var emailChangeToken by remember { mutableStateOf("") }
    var emailConfirmCode by remember { mutableStateOf("") }
    var emailBusy by remember { mutableStateOf(false) }
    var emailError by remember { mutableStateOf<String?>(null) }
    var emailSuccess by remember { mutableStateOf<String?>(null) }

    var phoneDraft by remember { mutableStateOf(phoneDisplayFromStored(savedPhone)) }
    var phonePassword by remember { mutableStateOf("") }
    var phoneBusy by remember { mutableStateOf(false) }
    var phoneError by remember { mutableStateOf<String?>(null) }
    var phoneSuccess by remember { mutableStateOf<String?>(null) }

    var newPassword by remember { mutableStateOf("") }
    var currentPassword by remember { mutableStateOf("") }
    var confirmPassword by remember { mutableStateOf("") }
    var passwordBusy by remember { mutableStateOf(false) }
    var passwordError by remember { mutableStateOf<String?>(null) }
    var passwordSuccess by remember { mutableStateOf<String?>(null) }

    var deleteFormOpen by remember { mutableStateOf(false) }
    var deletePassword by remember { mutableStateOf("") }
    var deleteConfirm by remember { mutableStateOf(false) }
    var deleteBusy by remember { mutableStateOf(false) }
    var deleteError by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(savedEmail) {
        emailDraft = savedEmail
        emailStep = EmailChangeStep.FORM
        emailPassword = ""
        emailChangeToken = ""
        emailConfirmCode = ""
        emailError = null
    }

    LaunchedEffect(savedPhone) {
        phoneDraft = phoneDisplayFromStored(savedPhone)
        phonePassword = ""
        phoneError = null
    }

    val emailDirty = emailDraft.trim() != savedEmail
    val emailPending = emailDirty || emailStep == EmailChangeStep.CONFIRM
    val emailIconVerified = emailVerified && !emailPending
    val phoneDirty = !phoneDraftEqualsStored(phoneDraft, savedPhone)
    val phoneIconVerified = phoneVerified && !phoneDirty
    val passwordPending = newPassword.isNotEmpty()

    fun refreshSecurityMeta() {
        if (fixtureMode) return
        scope.launch {
            val next = api.getSecurityStatus() ?: return@launch
            emailVerified = next.emailVerified
            phoneVerified = next.phoneVerified
        }
    }

    fun resetEmailExtras() {
        emailDraft = savedEmail
        emailPassword = ""
        emailChangeToken = ""
        emailConfirmCode = ""
        emailStep = EmailChangeStep.FORM
        emailError = null
        emailSuccess = null
    }

    fun onEmailDraftChange(value: String) {
        emailDraft = value
        emailError = null
        emailSuccess = null
        if (emailStep == EmailChangeStep.CONFIRM) {
            emailStep = EmailChangeStep.FORM
            emailChangeToken = ""
            emailConfirmCode = ""
        }
    }

    fun beginEmailChange() {
        emailError = null
        emailSuccess = null
        val validationKey = validateEmailBegin(emailDraft, emailPassword)
        if (validationKey != null) {
            emailError = strings.get(validationKey)
            return
        }
        if (fixtureMode) {
            emailChangeToken = "fixture-token"
            emailStep = EmailChangeStep.CONFIRM
            emailSuccess = strings.format(
                "mobile.settings_security.email_code_sent",
                "email" to emailDraft.trim(),
            )
            return
        }
        emailBusy = true
        scope.launch {
            val result = api.beginEmailChange(emailPassword.trim(), emailDraft.trim())
            if (result == null) {
                emailError = strings.get("mobile.settings_security.email_begin_error")
            } else {
                emailChangeToken = result.changeToken
                emailStep = EmailChangeStep.CONFIRM
                val devCode = result.devVerificationCode
                emailSuccess = if (!devCode.isNullOrEmpty()) {
                    strings.format(
                        "mobile.settings_security.email_code_sent_dev",
                        "email" to emailDraft.trim(),
                        "code" to devCode,
                    )
                } else {
                    strings.format(
                        "mobile.settings_security.email_code_sent",
                        "email" to emailDraft.trim(),
                    )
                }
            }
            emailBusy = false
        }
    }

    fun confirmEmailChange() {
        emailError = null
        val validationKey = validateEmailConfirm(emailConfirmCode)
        if (validationKey != null) {
            emailError = strings.get(validationKey)
            return
        }
        if (fixtureMode) {
            val nextEmail = emailDraft.trim()
            emailSuccess = strings.get("mobile.settings_security.email_updated")
            emailPassword = ""
            emailChangeToken = ""
            emailConfirmCode = ""
            emailStep = EmailChangeStep.FORM
            emailVerified = true
            onMeUpdated(me.copy(email = nextEmail))
            return
        }
        emailBusy = true
        scope.launch {
            val updatedEmail = api.confirmEmailChange(emailChangeToken, emailConfirmCode.trim())
            if (updatedEmail.isNullOrEmpty()) {
                emailError = strings.get("mobile.settings_security.email_confirm_error")
            } else {
                emailSuccess = strings.get("mobile.settings_security.email_updated")
                emailPassword = ""
                emailChangeToken = ""
                emailConfirmCode = ""
                emailStep = EmailChangeStep.FORM
                api.getMe()?.let { onMeUpdated(it) }
                refreshSecurityMeta()
            }
            emailBusy = false
        }
    }

    fun resetPhoneExtras() {
        phoneDraft = phoneDisplayFromStored(savedPhone)
        phonePassword = ""
        phoneError = null
        phoneSuccess = null
    }

    fun submitPhone() {
        phoneError = null
        phoneSuccess = null
        val validationKey = validatePhoneChange(phoneDraft, phonePassword)
        if (validationKey != null) {
            phoneError = strings.get(validationKey)
            return
        }
        val phoneForApi = phoneApiValue(phoneDraft)
        if (fixtureMode) {
            phoneSuccess = strings.get("mobile.settings_security.phone_updated")
            phonePassword = ""
            phoneVerified = false
            onMeUpdated(me.copy(phone = phoneForApi))
            return
        }
        phoneBusy = true
        scope.launch {
            val ok = api.changePhone(phonePassword.trim(), phoneForApi)
            if (ok) {
                phoneSuccess = strings.get("mobile.settings_security.phone_updated")
                phonePassword = ""
                api.getMe()?.let { onMeUpdated(it) }
                refreshSecurityMeta()
            } else {
                phoneError = strings.get("mobile.settings_security.phone_error")
            }
            phoneBusy = false
        }
    }

    fun resetPasswordExtras() {
        currentPassword = ""
        newPassword = ""
        confirmPassword = ""
        passwordError = null
        passwordSuccess = null
    }

    fun onNewPasswordChange(value: String) {
        newPassword = value
        passwordError = null
        passwordSuccess = null
        if (value.isEmpty()) {
            currentPassword = ""
            confirmPassword = ""
        }
    }

    fun submitPassword() {
        passwordError = null
        passwordSuccess = null
        val validationKey = validatePasswordChange(currentPassword, newPassword, confirmPassword)
        if (validationKey != null) {
            passwordError = strings.get(validationKey)
            return
        }
        if (fixtureMode) {
            currentPassword = ""
            newPassword = ""
            confirmPassword = ""
            passwordSuccess = strings.get("mobile.settings_security.password_changed")
            return
        }
        passwordBusy = true
        scope.launch {
            val ok = api.changePassword(currentPassword.trim(), newPassword)
            if (ok) {
                currentPassword = ""
                newPassword = ""
                confirmPassword = ""
                passwordSuccess = strings.get("mobile.settings_security.password_changed")
            } else {
                passwordError = strings.get("mobile.settings_security.password_error")
            }
            passwordBusy = false
        }
    }

    fun resetDeleteForm() {
        deletePassword = ""
        deleteConfirm = false
        deleteError = null
    }

    fun closeDeleteForm() {
        resetDeleteForm()
        deleteFormOpen = false
    }

    fun submitDeleteAccount() {
        deleteError = null
        val validationKey = validateDeleteAccount(deletePassword, deleteConfirm)
        if (validationKey != null) {
            deleteError = strings.get(validationKey)
            return
        }
        if (fixtureMode) {
            closeDeleteForm()
            return
        }
        deleteBusy = true
        scope.launch {
            val ok = api.deleteAccount(deletePassword.trim())
            if (ok) {
                deleteBusy = false
                closeDeleteForm()
                onAccountDeleted()
            } else {
                deleteError = strings.get("mobile.settings_security.delete_error")
                deleteBusy = false
            }
        }
    }

    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(scrollState)
                .padding(
                    start = sPx(15).dp,
                    end = sPx(15).dp,
                    top = sPx(15).dp,
                    bottom = listPaddingBottom,
                ),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = sPx(15).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_security.login_data"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        Column(modifier = Modifier.fillMaxWidth()) {
                            SecurityFieldLabel(
                                label = strings.get("mobile.settings_security.email"),
                                verified = emailIconVerified,
                                verifiedLabel = strings.get("mobile.settings_security.email_verified"),
                                unverifiedLabel = strings.get("mobile.settings_security.email_unverified"),
                            )
                            SettingsTextField(
                                value = emailDraft,
                                onValueChange = { onEmailDraftChange(it) },
                                placeholder = strings.get("mobile.settings_security.placeholder_none"),
                                enabled = !emailBusy,
                            )
                            if (emailPending) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(top = sPx(15).dp),
                                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    if (emailStep == EmailChangeStep.FORM) {
                                        SettingsTextField(
                                            value = emailPassword,
                                            onValueChange = { emailPassword = it },
                                            placeholder = strings.get(
                                                "mobile.settings_security.current_password",
                                            ),
                                            secure = true,
                                            enabled = !emailBusy,
                                        )
                                        SecurityFormActions {
                                            SettingsSoftButton(
                                                label = strings.get("mobile.settings_security.send_code"),
                                                primary = true,
                                                busy = emailBusy,
                                                onClick = { beginEmailChange() },
                                            )
                                            SettingsSoftButton(
                                                label = strings.get("mobile.common.cancel"),
                                                enabled = !emailBusy,
                                                onClick = { resetEmailExtras() },
                                            )
                                        }
                                    } else {
                                        SettingsTextField(
                                            value = emailConfirmCode,
                                            onValueChange = { raw -> emailConfirmCode = raw },
                                            placeholder = strings.get(
                                                "mobile.settings_security.code_from_email",
                                            ),
                                            numeric = true,
                                            enabled = !emailBusy,
                                            transform = { raw ->
                                                raw.filter { it in '0'..'9' }.take(6)
                                            },
                                        )
                                        SecurityFormActions {
                                            SettingsSoftButton(
                                                label = strings.get("mobile.settings_security.confirm"),
                                                primary = true,
                                                busy = emailBusy,
                                                onClick = { confirmEmailChange() },
                                            )
                                            SettingsSoftButton(
                                                label = strings.get("mobile.settings_security.back"),
                                                enabled = !emailBusy,
                                                onClick = {
                                                    emailStep = EmailChangeStep.FORM
                                                    emailConfirmCode = ""
                                                    emailSuccess = null
                                                },
                                            )
                                        }
                                    }
                                }
                            }
                            val emailErr = emailError
                            val emailOk = emailSuccess
                            if (!emailErr.isNullOrEmpty()) {
                                SettingsFeedbackText(emailErr, error = true)
                            }
                            if (!emailOk.isNullOrEmpty()) {
                                SettingsFeedbackText(emailOk, error = false, success = true)
                            }
                        }

                        Column(modifier = Modifier.fillMaxWidth()) {
                            SecurityFieldLabel(
                                label = strings.get("mobile.settings_security.phone"),
                                verified = phoneIconVerified,
                                statusHint = strings.get(
                                    "mobile.settings_security.phone_verify_unavailable",
                                ),
                            )
                            SettingsTextField(
                                value = phoneDraft,
                                onValueChange = { raw -> phoneDraft = raw },
                                placeholder = strings.get("mobile.settings_security.placeholder_none"),
                                enabled = !phoneBusy,
                                numeric = true,
                                transform = ::formatPhoneInput,
                            )
                            if (phoneDirty) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(top = sPx(15).dp),
                                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    SettingsTextField(
                                        value = phonePassword,
                                        onValueChange = { phonePassword = it },
                                        placeholder = strings.get(
                                            "mobile.settings_security.current_password",
                                        ),
                                        secure = true,
                                        enabled = !phoneBusy,
                                    )
                                    SecurityFormActions {
                                        SettingsSoftButton(
                                            label = strings.get("mobile.common.save"),
                                            primary = true,
                                            busy = phoneBusy,
                                            onClick = { submitPhone() },
                                        )
                                        SettingsSoftButton(
                                            label = strings.get("mobile.common.cancel"),
                                            enabled = !phoneBusy,
                                            onClick = { resetPhoneExtras() },
                                        )
                                    }
                                }
                            }
                            val phoneErr = phoneError
                            val phoneOk = phoneSuccess
                            if (!phoneErr.isNullOrEmpty()) {
                                SettingsFeedbackText(phoneErr, error = true)
                            }
                            if (!phoneOk.isNullOrEmpty()) {
                                SettingsFeedbackText(phoneOk, error = false, success = true)
                            }
                        }

                        Column(modifier = Modifier.fillMaxWidth()) {
                            SecurityFieldLabel(
                                label = strings.get("mobile.settings_security.password"),
                            )
                            SettingsTextField(
                                value = newPassword,
                                onValueChange = { onNewPasswordChange(it) },
                                placeholder = strings.get("mobile.settings_security.password_placeholder"),
                                secure = true,
                                enabled = !passwordBusy,
                            )
                            if (passwordPending) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(top = sPx(15).dp),
                                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    SettingsTextField(
                                        value = confirmPassword,
                                        onValueChange = { confirmPassword = it },
                                        placeholder = strings.get(
                                            "mobile.settings_security.confirm_password_placeholder",
                                        ),
                                        secure = true,
                                        enabled = !passwordBusy,
                                    )
                                    SettingsTextField(
                                        value = currentPassword,
                                        onValueChange = { currentPassword = it },
                                        placeholder = strings.get(
                                            "mobile.settings_security.current_password",
                                        ),
                                        secure = true,
                                        enabled = !passwordBusy,
                                    )
                                    SecurityFormActions {
                                        SettingsSoftButton(
                                            label = strings.get("mobile.settings_security.save_password"),
                                            primary = true,
                                            busy = passwordBusy,
                                            onClick = { submitPassword() },
                                        )
                                        SettingsSoftButton(
                                            label = strings.get("mobile.common.cancel"),
                                            enabled = !passwordBusy,
                                            onClick = { resetPasswordExtras() },
                                        )
                                    }
                                }
                            }
                            val passwordErr = passwordError
                            val passwordOk = passwordSuccess
                            if (!passwordErr.isNullOrEmpty()) {
                                SettingsFeedbackText(passwordErr, error = true)
                            }
                            if (!passwordOk.isNullOrEmpty()) {
                                SettingsFeedbackText(passwordOk, error = false, success = true)
                            }
                        }
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_security.account_deletion"))
                    if (!deleteFormOpen) {
                        DeleteAccountCard(
                            strings = strings,
                            onClick = {
                                resetDeleteForm()
                                deleteFormOpen = true
                            },
                        )
                    } else {
                        DeleteAccountForm(
                            strings = strings,
                            password = deletePassword,
                            confirmed = deleteConfirm,
                            busy = deleteBusy,
                            error = deleteError,
                            onPasswordChange = { deletePassword = it },
                            onConfirmChange = { deleteConfirm = it },
                            onSubmit = { submitDeleteAccount() },
                            onCancel = { closeDeleteForm() },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SecurityFieldLabel(
    label: String,
    verified: Boolean? = null,
    verifiedLabel: String = "",
    unverifiedLabel: String = "",
    statusHint: String? = null,
) {
    val palette = LocalFloraPalette.current
    val isVerified = verified == true
    val shiftPx = with(LocalDensity.current) { (if (isVerified) (-3).dp else (-8f / 3f).dp).toPx() }
    val shiftXPx = with(LocalDensity.current) { (-1f / 3f).dp.toPx() }
    val description = statusHint ?: if (isVerified) verifiedLabel else unverifiedLabel
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = sPx(30).dp)
            .padding(start = sPx(2).dp, bottom = sPx(5).dp),
        horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
        verticalAlignment = Alignment.Top,
    ) {
        Text(
            text = label,
            modifier = Modifier.align(Alignment.Top),
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.gray,
                letterSpacing = 0.45,
                lineHeight = 20,
                includeFontPadding = false,
                lineHeightStyle = LineHeightStyle(
                    alignment = LineHeightStyle.Alignment.Center,
                    trim = LineHeightStyle.Trim.None,
                ),
            ),
            maxLines = 1,
        )
        if (verified != null) {
            Box(
                modifier = Modifier.height(sPx(20).dp),
                contentAlignment = Alignment.BottomCenter,
            ) {
                Box(
                    modifier = Modifier
                        .graphicsLayer {
                            translationX = shiftXPx
                            translationY = shiftPx
                        }
                        .semantics { contentDescription = description },
                ) {
                    if (isVerified) {
                        Ionicon(
                            name = "checkmark",
                            size = sPx(16).sp,
                            color = palette.greenLight,
                        )
                    } else {
                        Text(
                            text = "×",
                            style = rnTextStyle(
                                fontSize = 19,
                                weight = FontWeight.Light,
                                color = SettingsDangerText,
                                lineHeight = 19,
                                includeFontPadding = false,
                            ),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SecurityFormActions(content: @Composable () -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = sPx(5).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        content()
    }
}

@Composable
private fun DeleteAccountCard(
    strings: FloraStrings,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = sPx(75).dp)
            .clip(shape)
            .background(palette.overlay(0.02f))
            .border(1.dp, palette.overlay(0.08f), shape)
            .padding(
                start = sPx(15).dp * 1.5f + 1.dp,
                end = sPx(15).dp * 1.5f + 1.dp,
                top = sPx(15).dp + 1.dp,
                bottom = sPx(15).dp + 1.dp,
            ),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(sPx(30).dp),
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            SettingsCardTitle(strings.get("mobile.settings_security.delete_irreversible"))
            SettingsCardDescription(strings.get("mobile.settings_security.account_deletion_body"))
        }
        Box(
            modifier = Modifier
                .heightIn(min = sPx(40).dp)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onClick,
                )
                .padding(vertical = sPx(5).dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            val actionShiftXPx = with(LocalDensity.current) { (2f / 3f).dp.toPx() }
            val actionShiftYPx = with(LocalDensity.current) { (-1f / 3f).dp.toPx() }
            Text(
                text = strings.get("mobile.common.delete"),
                modifier = Modifier.graphicsLayer {
                    translationX = actionShiftXPx
                    translationY = actionShiftYPx
                },
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = SettingsDangerText,
                    letterSpacing = 0.42,
                ),
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun DeleteAccountForm(
    strings: FloraStrings,
    password: String,
    confirmed: Boolean,
    busy: Boolean,
    error: String?,
    onPasswordChange: (String) -> Unit,
    onConfirmChange: (Boolean) -> Unit,
    onSubmit: () -> Unit,
    onCancel: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(palette.overlay(0.03f))
            .border(1.dp, palette.overlay(0.08f), shape)
            .padding(sPx(15).dp + 1.dp),
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        SettingsSectionHint(strings.get("mobile.settings_security.delete_hint"))
        SettingsTextField(
            value = password,
            onValueChange = onPasswordChange,
            placeholder = strings.get("mobile.settings_security.current_password"),
            secure = true,
            enabled = !busy,
        )
        SettingsConfirmCheck(
            checked = confirmed,
            label = strings.get("mobile.settings_security.delete_confirm_label"),
            onChange = onConfirmChange,
            disabled = busy,
        )
        SecurityFormActions {
            SettingsDangerButton(
                label = strings.get("mobile.settings_security.delete_forever"),
                busy = busy,
                onClick = onSubmit,
            )
            SettingsSoftButton(
                label = strings.get("mobile.common.cancel"),
                enabled = !busy,
                onClick = onCancel,
            )
        }
        if (!error.isNullOrEmpty()) {
            SettingsFeedbackText(error, error = true)
        }
    }
}

@Composable
private fun SettingsDangerButton(
    label: String,
    onClick: () -> Unit,
    busy: Boolean = false,
    enabled: Boolean = true,
) {
    val shape = RoundedCornerShape(sPx(10).dp)
    Box(
        modifier = Modifier
            .height(sPx(45).dp)
            .widthIn(min = sPx(120).dp)
            .clip(shape)
            .background(SettingsDangerText.copy(alpha = 0.15f))
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                enabled = enabled && !busy,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(30).dp),
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = SettingsDangerText,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
        } else {
            Text(
                text = label,
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = SettingsDangerText,
                    letterSpacing = 0.42,
                ),
                maxLines = 1,
            )
        }
    }
}
