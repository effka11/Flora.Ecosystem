package social.flora.mobile.shell.auth

/** Field-level failures the sign-in form can show next to an input. */
enum class ShellFieldError {
    EmailRequired,
    EmailInvalid,
    PasswordRequired,
}

/** Validation outcome of [validateCredentials]; `null` means the field is valid. */
data class ShellValidation(
    val emailError: ShellFieldError?,
    val passwordError: ShellFieldError?,
) {
    val hasErrors: Boolean
        get() = emailError != null || passwordError != null
}

private val EmailPattern = Regex("""^[^@\s]+@[^@\s]+\.[^@\s]+$""")

/**
 * Validates the debug sign-in form. The email is trimmed before the checks; the
 * password is used as entered because leading and trailing spaces are legal.
 */
fun validateCredentials(email: String, password: String): ShellValidation {
    val trimmedEmail = email.trim()
    val emailError = when {
        trimmedEmail.isEmpty() -> ShellFieldError.EmailRequired
        !EmailPattern.matches(trimmedEmail) -> ShellFieldError.EmailInvalid
        else -> null
    }
    val passwordError = if (password.isEmpty()) ShellFieldError.PasswordRequired else null
    return ShellValidation(emailError = emailError, passwordError = passwordError)
}
