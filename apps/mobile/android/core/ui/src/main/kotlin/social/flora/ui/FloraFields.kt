package social.flora.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.error as semanticsError
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings

/** Single-line (or multi-line) text field styled from the active palette. */
@Composable
fun FloraTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    isPassword: Boolean = false,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    imeAction: ImeAction? = null,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    singleLine: Boolean = true,
    error: String? = null,
    isError: Boolean = error != null,
    enabled: Boolean = true,
    leadingIcon: ImageVector? = null,
    trailingIcon: ImageVector? = null,
    trailingIconDescription: String? = null,
    onTrailingIconClick: (() -> Unit)? = null,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    var passwordVisible by rememberSaveable { mutableStateOf(false) }
    val effectiveKeyboardOptions = if (imeAction != null) {
        keyboardOptions.copy(imeAction = imeAction)
    } else {
        keyboardOptions
    }
    val effectiveVisualTransformation: VisualTransformation =
        if (isPassword && !passwordVisible) {
            PasswordVisualTransformation()
        } else {
            VisualTransformation.None
        }
    val effectiveTrailingIcon: ImageVector? = when {
        isPassword -> if (passwordVisible) FloraIcons.visibilityOff else FloraIcons.visibility
        else -> trailingIcon
    }
    val effectiveTrailingDescription: String? = when {
        isPassword -> strings.get(
            if (passwordVisible) "mobile.auth.action.hide_password" else "mobile.auth.action.show_password",
        )

        else -> trailingIconDescription
    }
    val effectiveTrailingClick: (() -> Unit)? = when {
        isPassword -> {
            { passwordVisible = !passwordVisible }
        }

        trailingIcon != null -> onTrailingIconClick
        else -> null
    }
    val shape = RoundedCornerShape(sPx(12).dp)
    val borderColor = if (isError) palette.signal else palette.grayDivider
    val textColor = if (enabled) palette.textPrimary else palette.textMuted
    val textStyle = floraTextStyle(
        n = 15,
        lineHeightRatio = 1.3f,
        color = textColor,
    )
    Box(
        modifier = modifier
            .fillMaxSize()
            .clip(shape)
            .background(if (enabled) palette.accentFillSubtle else palette.accentFillSubtle.copy(alpha = 0.5f))
            .border(1.dp, borderColor, shape)
            .semantics { if (error != null) semanticsError(error) }
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        contentAlignment = Alignment.CenterStart,
    ) {
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            modifier = Modifier.fillMaxSize(),
            enabled = enabled,
            textStyle = textStyle,
            singleLine = singleLine,
            visualTransformation = effectiveVisualTransformation,
            keyboardOptions = effectiveKeyboardOptions,
            keyboardActions = keyboardActions,
            cursorBrush = SolidColor(palette.accent),
            decorationBox = { innerTextField ->
                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = sPx(12).dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (leadingIcon != null) {
                        FloraIcon(
                            icon = leadingIcon,
                            contentDescription = null,
                            tint = palette.textMuted,
                            size = sPx(20).dp,
                        )
                        Spacer(Modifier.width(sPx(8).dp))
                    }
                    Box(
                        modifier = Modifier.weight(1f),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (value.isEmpty() && placeholder != null) {
                            FloraText(
                                text = placeholder,
                                style = textStyle,
                                color = palette.textMuted,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        innerTextField()
                    }
                    if (effectiveTrailingIcon != null) {
                        if (effectiveTrailingClick != null) {
                            FloraIconButton(
                                icon = effectiveTrailingIcon,
                                contentDescription = effectiveTrailingDescription,
                                onClick = effectiveTrailingClick,
                                modifier = Modifier.size(sPx(32).dp),
                                enabled = enabled,
                                tint = palette.textSecondary,
                                iconSize = sPx(20).dp,
                            )
                        } else {
                            FloraIcon(
                                icon = effectiveTrailingIcon,
                                contentDescription = effectiveTrailingDescription,
                                tint = palette.textMuted,
                                size = sPx(20).dp,
                            )
                        }
                    }
                }
            },
        )
    }
}

/** Search input with leading magnifier and a clear button while non-empty. */
@Composable
fun FloraSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String = LocalFloraStrings.current.get("mobile.common.search"),
    enabled: Boolean = true,
    onClear: (() -> Unit)? = null,
    keyboardOptions: KeyboardOptions = KeyboardOptions(
        keyboardType = KeyboardType.Text,
        imeAction = ImeAction.Search,
    ),
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    testTag: String? = null,
) {
    val strings = LocalFloraStrings.current
    FloraTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier,
        placeholder = placeholder,
        keyboardOptions = keyboardOptions,
        keyboardActions = keyboardActions,
        singleLine = true,
        enabled = enabled,
        leadingIcon = FloraIcons.search,
        trailingIcon = if (value.isNotEmpty()) FloraIcons.close else null,
        trailingIconDescription = strings.get("mobile.common.close"),
        onTrailingIconClick = if (value.isNotEmpty()) {
            { if (onClear != null) onClear() else onValueChange("") }
        } else {
            null
        },
        testTag = testTag,
    )
}

/** Read-only select field: shows the current value (or placeholder) and chevron. */
@Composable
fun FloraSelectField(
    value: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    enabled: Boolean = true,
    leadingIcon: ImageVector? = null,
    trailingIcon: ImageVector = FloraIcons.chevronDown,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    val hasValue = !value.isNullOrEmpty()
    Row(
        modifier = modifier
            .fillMaxSize()
            .clip(shape)
            .background(if (enabled) palette.accentFillSubtle else palette.accentFillSubtle.copy(alpha = 0.5f))
            .border(1.dp, palette.grayDivider, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier)
            .padding(horizontal = sPx(12).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (leadingIcon != null) {
            FloraIcon(
                icon = leadingIcon,
                contentDescription = null,
                tint = palette.textMuted,
                size = sPx(20).dp,
            )
            Spacer(Modifier.width(sPx(8).dp))
        }
        FloraText(
            text = if (hasValue) value.orEmpty() else placeholder.orEmpty(),
            style = FloraTextStyles.body(),
            color = if (hasValue && enabled) palette.textPrimary else palette.textMuted,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        FloraIcon(
            icon = trailingIcon,
            contentDescription = null,
            tint = palette.textMuted,
            size = sPx(20).dp,
        )
    }
}

/** Filter/tab chip; selected state uses the accent fill, optional click toggles it. */
@Composable
fun FloraChip(
    label: String,
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    enabled: Boolean = true,
    onClick: (() -> Unit)? = null,
    leadingIcon: ImageVector? = null,
    trailingIcon: ImageVector? = null,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(50)
    val contentColor = when {
        !enabled -> palette.textMuted
        selected -> palette.bg
        else -> palette.textSecondary
    }
    Row(
        modifier = modifier
            .fillMaxSize()
            .clip(shape)
            .background(if (selected) palette.accent else palette.accentFillSubtle)
            .border(1.dp, if (selected) Color.Transparent else palette.grayDivider, shape)
            .then(
                if (onClick != null) {
                    Modifier.clickable(enabled = enabled, role = Role.Button, onClick = onClick)
                } else {
                    Modifier
                },
            )
            .semantics { this.selected = selected }
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier)
            .padding(horizontal = sPx(10).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (leadingIcon != null) {
            FloraIcon(
                icon = leadingIcon,
                contentDescription = null,
                tint = contentColor,
                size = sPx(16).dp,
            )
            Spacer(Modifier.width(sPx(4).dp))
        }
        FloraText(
            text = label,
            style = FloraTextStyles.label(),
            color = contentColor,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (trailingIcon != null) {
            Spacer(Modifier.width(sPx(4).dp))
            FloraIcon(
                icon = trailingIcon,
                contentDescription = null,
                tint = contentColor,
                size = sPx(16).dp,
            )
        }
    }
}
