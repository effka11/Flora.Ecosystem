package social.flora.mobile.shell.auth

/** Failures the debug complete-profile form can show. */
enum class ShellProfileError {
    NameRequired,
    UsernameRequired,
    UsernameInvalid,
    SaveFailed,
}

/**
 * Validation outcome of [validateProfile]. [normalizedUsername] mirrors the
 * source form: leading `@` signs are stripped and the rest is lowercased;
 * [normalizedName] is trimmed. [error] is `null` when both fields are valid.
 */
data class ShellProfileValidation(
    val normalizedName: String,
    val normalizedUsername: String,
    val error: ShellProfileError?,
) {
    val isValid: Boolean
        get() = error == null
}

private val LeadingAts = Regex("""^@+""")

private val UsernamePattern = Regex("""^[a-z0-9_]{3,50}$""")

/** Lowercases the nickname and strips leading `@` signs, as `complete-profile.tsx` does. */
fun normalizeProfileUsername(value: String): String =
    value.replace(LeadingAts, "").lowercase()

/**
 * Validates the debug complete-profile form. The order and the texts follow
 * `apps/mobile/app/(auth)/complete-profile.tsx`: trimmed name, then trimmed
 * nickname with leading `@` signs removed, then the `^[a-z0-9_]{3,50}$` shape.
 */
fun validateProfile(displayName: String, username: String): ShellProfileValidation {
    val name = displayName.trim()
    val nickname = normalizeProfileUsername(username.trim())
    val error = when {
        name.isEmpty() -> ShellProfileError.NameRequired
        nickname.isEmpty() -> ShellProfileError.UsernameRequired
        !UsernamePattern.matches(nickname) -> ShellProfileError.UsernameInvalid
        else -> null
    }
    return ShellProfileValidation(
        normalizedName = name,
        normalizedUsername = nickname,
        error = error,
    )
}

/**
 * Error shown after a submit. The debug shell has no profile API until the DPoP
 * token-binding gate closes, so a valid form reports the source generic failure
 * immediately instead of inventing a saved profile.
 */
fun profileSubmitError(validation: ShellProfileValidation): ShellProfileError =
    validation.error ?: ShellProfileError.SaveFailed
