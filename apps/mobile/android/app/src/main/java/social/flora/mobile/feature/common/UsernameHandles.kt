package social.flora.mobile.feature.common

private val LEADING_AT_PREFIX = Regex("^@+")

/** Strips every leading `@` from a handle without trimming whitespace. */
internal fun stripLeadingAt(raw: String): String = raw.replace(LEADING_AT_PREFIX, "")
