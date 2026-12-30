package social.flora.design

import androidx.compose.runtime.Composable
import kotlin.math.roundToInt

/**
 * Grid typography helpers from plan §4.2:
 * `sPx(n, s) = round(n * s)`, `kegl(n, s) = max(1, sPx(n, s))`,
 * `tracking(n, s) = n * s`.
 *
 * Pure overloads take the template scale explicitly; `@Composable` overloads
 * read the live scale from [LocalFloraGrid].
 */
fun sPx(n: Int, s: Double): Int = (n * s).roundToInt()

fun kegl(n: Int, s: Double): Int = maxOf(1, sPx(n, s))

fun tracking(n: Double, s: Double): Double = n * s

fun tracking(n: Int, s: Double): Double = n * s

fun sPx(n: Int, grid: FloraGrid): Int = sPx(n, grid.s)

fun kegl(n: Int, grid: FloraGrid): Int = kegl(n, grid.s)

fun tracking(n: Double, grid: FloraGrid): Double = tracking(n, grid.s)

fun tracking(n: Int, grid: FloraGrid): Double = tracking(n.toDouble(), grid.s)

/** Extra-grid size at the live grid scale. */
@Composable
fun sPx(n: Int): Int = sPx(n, LocalFloraGrid.current.s)

/** Text size (kegel) at the live grid scale, never below 1. */
@Composable
fun kegl(n: Int): Int = kegl(n, LocalFloraGrid.current.s)

/** Letter spacing at the live grid scale. */
@Composable
fun tracking(n: Double): Double = tracking(n, LocalFloraGrid.current.s)

/** Letter spacing at the live grid scale. */
@Composable
fun tracking(n: Int): Double = tracking(n.toDouble(), LocalFloraGrid.current.s)

/** Returns `true` for right-to-left language tags (`ar`, `ar-EG`, ...). */
fun floraIsRtl(locale: String?): Boolean {
    val primary = locale
        ?.trim()
        ?.substringBefore(';')
        ?.trim()
        ?.split('-', '_')
        ?.firstOrNull()
        ?.lowercase()
    return primary == "ar"
}
