package expo.modules.florafrci

/**
 * JNI surface of `libfrc_i_mobile_ffi.so` (`products/frc/crates/frc_i_mobile_ffi`).
 *
 * The library exports `Java_expo_modules_florafrci_FloraFrcINative_*` symbols, so the
 * package and object names must stay verbatim for JNI short-name lookup to resolve.
 */
internal object FloraFrcINative {
    val loaded: Boolean = try {
        System.loadLibrary("frc_i_mobile_ffi")
        true
    } catch (_: UnsatisfiedLinkError) {
        false
    } catch (_: SecurityException) {
        false
    }

    external fun encodeFile(inputPath: String, outputPath: String, quality: Int): Int

    external fun decodeFile(inputPath: String, outputPath: String): Int

    external fun decodeFileScaled(
        inputPath: String,
        outputPath: String,
        maxDimension: Int,
        quality: Int,
    ): Int

    external fun readInfo(inputPath: String, out: IntArray): Int
}
