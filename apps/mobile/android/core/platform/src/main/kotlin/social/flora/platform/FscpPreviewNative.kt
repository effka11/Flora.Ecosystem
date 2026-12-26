package social.flora.platform

import androidx.annotation.Keep

/**
 * Direct JNI binding of `libfscp_mobile_ffi.so`'s secure-push preview C ABI.
 *
 * The native shim (`libfscp_mobile_ffi.so` + our `libflora_fscp_jni.so`) resolves
 * `fscp_mobile_generate_preview_keypair` / `fscp_mobile_open_notification_preview`
 * and registers these methods with `RegisterNatives` in `JNI_OnLoad`. Outputs
 * are UTF-8 bytes decoded here, so the caller gets plain Kotlin strings without
 * modified-UTF-8 pitfalls and without any reflection/Expo dependency.
 */
@Keep
object FscpPreviewNative {
    private val loaded: Boolean = runCatching {
        System.loadLibrary("flora_fscp_jni")
        true
    }.getOrDefault(false)

    val available: Boolean get() = loaded

    fun generateKeypair(): String? {
        if (!loaded) return null
        return runCatching {
            nativeGenerateKeypair()?.toString(Charsets.UTF_8)
        }.getOrNull()
    }

    fun openPreview(
        wire: String,
        recipientUserUuid: String,
        installationUuid: String,
        previewKeyId: String,
        privateKeyBase64Url: String,
    ): String? {
        if (!loaded) return null
        return runCatching {
            nativeOpenPreview(
                wire,
                recipientUserUuid,
                installationUuid,
                previewKeyId,
                privateKeyBase64Url,
            )?.toString(Charsets.UTF_8)
        }.getOrNull()
    }

    @Keep
    private external fun nativeGenerateKeypair(): ByteArray?

    @Keep
    private external fun nativeOpenPreview(
        wire: String,
        recipientUserUuid: String,
        installationUuid: String,
        previewKeyId: String,
        privateKeyBase64Url: String,
    ): ByteArray?
}
