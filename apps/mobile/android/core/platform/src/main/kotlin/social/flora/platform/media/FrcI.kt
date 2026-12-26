package social.flora.platform.media

/** Result of one FRC-I native call, closed and token-free. */
sealed interface FrcIOutcome<out T> {
    data class Success<T>(val value: T) : FrcIOutcome<T>

    data class Failure(val code: Int, val message: String) : FrcIOutcome<Nothing>

    data object Unavailable : FrcIOutcome<Nothing>
}

data class FrcIInfo(
    val width: Int,
    val height: Int,
)

private object FrcINative {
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

/**
 * Kotlin wrapper over `libfrc_i_mobile_ffi.so` (`products/frc/crates/frc_i_mobile_ffi`),
 * mirroring the `flora-frc-i` Expo module contract (encode/decode/scaled/info).
 *
 * The library is loaded lazily once; a missing `.so` or a security refusal maps to
 * [FrcIOutcome.Unavailable] without throwing, so callers can fall back to the
 * platform bitmap codec.
 */
object FrcI {
    fun isAvailable(): Boolean = FrcINative.loaded

    fun encodeFile(
        inputPath: String,
        outputPath: String,
        quality: Int = MediaLogic.FRC_DEFAULT_QUALITY,
    ): FrcIOutcome<Unit> {
        if (!FrcINative.loaded) return FrcIOutcome.Unavailable
        val input = MediaLogic.normalizeFilePath(inputPath)
        val output = MediaLogic.normalizeFilePath(outputPath)
        if (input == null || output == null) {
            return FrcIOutcome.Failure(
                MediaLogic.FRC_MOBILE_FFI_INVALID_ARGUMENT,
                "FRC-I paths are invalid.",
            )
        }
        if (!MediaLogic.isValidFrcQuality(quality)) {
            return FrcIOutcome.Failure(
                MediaLogic.FRC_MOBILE_FFI_INVALID_ARGUMENT,
                "FRC-I quality must be in 1..100.",
            )
        }
        return try {
            val code = FrcINative.encodeFile(input, output, quality)
            if (code == MediaLogic.FRC_MOBILE_FFI_OK) {
                FrcIOutcome.Success(Unit)
            } else {
                FrcIOutcome.Failure(code, "FRC-I encode failed: ${MediaLogic.frcStatusMessage(code)}")
            }
        } catch (_: LinkageError) {
            FrcIOutcome.Unavailable
        }
    }

    fun decodeFile(
        inputPath: String,
        outputPath: String,
    ): FrcIOutcome<Unit> {
        if (!FrcINative.loaded) return FrcIOutcome.Unavailable
        val input = MediaLogic.normalizeFilePath(inputPath)
        val output = MediaLogic.normalizeFilePath(outputPath)
        if (input == null || output == null) {
            return FrcIOutcome.Failure(
                MediaLogic.FRC_MOBILE_FFI_INVALID_ARGUMENT,
                "FRC-I paths are invalid.",
            )
        }
        return try {
            val code = FrcINative.decodeFile(input, output)
            if (code == MediaLogic.FRC_MOBILE_FFI_OK) {
                FrcIOutcome.Success(Unit)
            } else {
                FrcIOutcome.Failure(code, "FRC-I decode failed: ${MediaLogic.frcStatusMessage(code)}")
            }
        } catch (_: LinkageError) {
            FrcIOutcome.Unavailable
        }
    }

    fun decodeFileScaled(
        inputPath: String,
        outputPath: String,
        maxDimension: Int = MediaLogic.FRC_INGEST_MAX_DIMENSION,
        quality: Int = MediaLogic.FRC_DEFAULT_QUALITY,
    ): FrcIOutcome<DecodedImageFormat> {
        if (!FrcINative.loaded) return FrcIOutcome.Unavailable
        val input = MediaLogic.normalizeFilePath(inputPath)
        val output = MediaLogic.normalizeFilePath(outputPath)
        if (input == null || output == null) {
            return FrcIOutcome.Failure(
                MediaLogic.FRC_MOBILE_FFI_INVALID_ARGUMENT,
                "FRC-I paths are invalid.",
            )
        }
        if (!MediaLogic.isValidFrcMaxDimension(maxDimension)) {
            return FrcIOutcome.Failure(
                MediaLogic.FRC_MOBILE_FFI_INVALID_ARGUMENT,
                "FRC-I max dimension must be positive.",
            )
        }
        if (!MediaLogic.isValidFrcQuality(quality)) {
            return FrcIOutcome.Failure(
                MediaLogic.FRC_MOBILE_FFI_INVALID_ARGUMENT,
                "FRC-I quality must be in 1..100.",
            )
        }
        return try {
            val code = FrcINative.decodeFileScaled(input, output, maxDimension, quality)
            val format = DecodedImageFormat.fromFrcDecodeCode(code)
            if (format != null) {
                FrcIOutcome.Success(format)
            } else {
                FrcIOutcome.Failure(
                    code,
                    "FRC-I decodeFileScaled failed: ${MediaLogic.frcStatusMessage(code)}",
                )
            }
        } catch (_: LinkageError) {
            FrcIOutcome.Unavailable
        }
    }

    fun readInfo(inputPath: String): FrcIOutcome<FrcIInfo> {
        if (!FrcINative.loaded) return FrcIOutcome.Unavailable
        val input = MediaLogic.normalizeFilePath(inputPath)
            ?: return FrcIOutcome.Failure(
                MediaLogic.FRC_MOBILE_FFI_INVALID_ARGUMENT,
                "FRC-I path is invalid.",
            )
        return try {
            val out = IntArray(2)
            val code = FrcINative.readInfo(input, out)
            if (code == MediaLogic.FRC_MOBILE_FFI_OK) {
                FrcIOutcome.Success(FrcIInfo(out[0], out[1]))
            } else {
                FrcIOutcome.Failure(code, "FRC-I readInfo failed: ${MediaLogic.frcStatusMessage(code)}")
            }
        } catch (_: LinkageError) {
            FrcIOutcome.Unavailable
        }
    }
}
