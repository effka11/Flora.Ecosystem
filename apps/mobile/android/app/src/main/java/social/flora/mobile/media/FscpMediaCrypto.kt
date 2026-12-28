@file:OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)

package social.flora.mobile.media

import java.security.GeneralSecurityException
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlin.io.encoding.Base64
import org.bouncycastle.crypto.macs.Poly1305
import org.bouncycastle.crypto.params.KeyParameter
import social.flora.platform.media.MediaLogic

/** Media encryption descriptor of an FSCP message media block (`fscp_v2.md` §11). */
sealed interface FscpMediaEncryption {
    /** Legacy blob sealing: AES-GCM with the 16-byte tag appended to the ciphertext. */
    data class AesGcm(
        val keyBase64Url: String,
        val nonceBase64Url: String,
    ) : FscpMediaEncryption

    /** v2 media stream: libsodium `xchacha20-poly1305-stream` over 64 KiB chunks. */
    data class XChaCha20StreamV2(
        val keyBase64Url: String,
        val headerBase64Url: String,
        val chunkSize: Int,
        val size: Long,
    ) : FscpMediaEncryption
}

const val FSCP_MEDIA_STREAM_CHUNK_SIZE: Int = 65536
const val FSCP_MEDIA_IMAGE_CONTENT_TYPE: String = "image/x-flora-frc-i"
const val FSCP_MEDIA_BINARY_CONTENT_TYPE: String = "application/octet-stream"

/** §11 encrypted-stream caps: image 5 MiB, voice 14 MiB (server `media_cap_v2`). */
const val FSCP_MEDIA_IMAGE_STREAM_CAP: Long = 5L * 1024L * 1024L
const val FSCP_MEDIA_VOICE_STREAM_CAP: Long = 14L * 1024L * 1024L

private const val SECRETSTREAM_KEY_BYTES = 32
private const val SECRETSTREAM_HEADER_BYTES = 24
private const val SECRETSTREAM_TAG_BYTES = 16
private const val SECRETSTREAM_ABYTES = 17
private const val SECRETSTREAM_TAG_MESSAGE = 0x00
private const val SECRETSTREAM_TAG_FINAL = 0x03
private const val AES_GCM_TAG_BYTES = 16
private const val AES_GCM_NONCE_BYTES = 12
private const val AES_GCM_TAG_BITS = AES_GCM_TAG_BYTES * 8
private const val MAX_MEDIA_BASE64_CHARS = 8192

private val CHACHA20_SIGMA = intArrayOf(
    0x61707865,
    0x3320646e,
    0x79622d32,
    0x6b206574,
)

private val MAX_MEDIA_PLAIN_BYTES: Long = FSCP_MEDIA_VOICE_STREAM_CAP
private val FSCP_MEDIA_RANDOM = SecureRandom()
private val MediaBase64Url: Base64 =
    Base64.UrlSafe.withPadding(Base64.PaddingOption.ABSENT_OPTIONAL)

/** Result of sealing one §11 media stream: the opaque bytes plus the client-side descriptor. */
class FscpSealedMediaStream(
    val stream: ByteArray,
    val encryption: FscpMediaEncryption.XChaCha20StreamV2,
)

/** §11 stream length formula `24 + size + 17 * max(1, ceil(size / 65536))`; `-1` for negative size. */
internal fun fscpMediaStreamLengthV2(size: Long): Long {
    if (size < 0L) return -1L
    val chunks = maxOf(
        1L,
        (size + FSCP_MEDIA_STREAM_CHUNK_SIZE - 1) / FSCP_MEDIA_STREAM_CHUNK_SIZE,
    )
    return SECRETSTREAM_HEADER_BYTES.toLong() + size + SECRETSTREAM_ABYTES.toLong() * chunks
}

internal fun fscpMediaFitsStreamCapV2(plaintextBytes: Long, cap: Long): Boolean =
    plaintextBytes >= 0L && fscpMediaStreamLengthV2(plaintextBytes) in 0..cap

/** Decrypts one media block; `null` means malformed descriptor, wrong size or failed authentication. */
internal fun fscpDecryptMedia(
    encryption: FscpMediaEncryption,
    ciphertext: ByteArray,
): ByteArray? = when (encryption) {
    is FscpMediaEncryption.AesGcm -> fscpDecryptAesGcm(encryption, ciphertext)
    is FscpMediaEncryption.XChaCha20StreamV2 -> fscpOpenMediaStreamV2(ciphertext, encryption)
}

private fun fscpDecryptAesGcm(
    encryption: FscpMediaEncryption.AesGcm,
    ciphertext: ByteArray,
): ByteArray? {
    if (ciphertext.size <= AES_GCM_TAG_BYTES) return null
    if (ciphertext.size.toLong() - AES_GCM_TAG_BYTES > MAX_MEDIA_PLAIN_BYTES) return null
    val key = decodeFscpBase64Url(encryption.keyBase64Url) ?: return null
    if (key.size != 16 && key.size != 24 && key.size != SECRETSTREAM_KEY_BYTES) return null
    val nonce = decodeFscpBase64Url(encryption.nonceBase64Url) ?: return null
    if (nonce.size != AES_GCM_NONCE_BYTES) return null
    return try {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.DECRYPT_MODE,
            SecretKeySpec(key, "AES"),
            GCMParameterSpec(AES_GCM_TAG_BITS, nonce),
        )
        val plain = cipher.doFinal(ciphertext)
        if (plain.size.toLong() <= MAX_MEDIA_PLAIN_BYTES) plain else null
    } catch (_: GeneralSecurityException) {
        null
    } catch (_: IllegalArgumentException) {
        null
    }
}

/**
 * Seals `plaintext` into one §11 media stream `header ‖ chunk…` (libsodium
 * `crypto_secretstream_xchacha20poly1305`, byte-compatible with
 * `products/fscp/crates/fscp_crypto/src/v2/secretstream.rs`).
 *
 * The key/header are caller-supplied for deterministic vectors; production callers omit them
 * and get fresh SecureRandom values. `null` means invalid key/header sizes or an oversized
 * plaintext.
 */
internal fun fscpSealMediaStreamV2(
    plaintext: ByteArray,
    key: ByteArray = randomFscpBytes(SECRETSTREAM_KEY_BYTES),
    header: ByteArray = randomFscpBytes(SECRETSTREAM_HEADER_BYTES),
): FscpSealedMediaStream? {
    if (key.size != SECRETSTREAM_KEY_BYTES) return null
    if (header.size != SECRETSTREAM_HEADER_BYTES) return null
    if (plaintext.size.toLong() > MAX_MEDIA_PLAIN_BYTES) return null
    val chunks = maxOf(
        1,
        (plaintext.size + FSCP_MEDIA_STREAM_CHUNK_SIZE - 1) / FSCP_MEDIA_STREAM_CHUNK_SIZE,
    )
    val expectedLength = fscpMediaStreamLengthV2(plaintext.size.toLong())
    if (expectedLength < 0L || expectedLength > Int.MAX_VALUE) return null
    val stream = ByteArray(expectedLength.toInt())
    System.arraycopy(header, 0, stream, 0, SECRETSTREAM_HEADER_BYTES)

    val subkey = fscpHChaCha20(key, header.copyOfRange(0, 16))
    val inonce = header.copyOfRange(16, SECRETSTREAM_HEADER_BYTES)
    var counter = 1
    var plainOffset = 0
    var streamOffset = SECRETSTREAM_HEADER_BYTES
    for (index in 0 until chunks) {
        val finalChunk = index == chunks - 1
        val chunkLength = minOf(
            FSCP_MEDIA_STREAM_CHUNK_SIZE,
            plaintext.size - plainOffset,
        )
        val nonce = ByteArray(12)
        writeLe32(nonce, 0, counter)
        System.arraycopy(inonce, 0, nonce, 4, 8)
        val block0 = fscpChaCha20Block(subkey, 0, nonce)
        val polyKey = block0.copyOfRange(0, 32)
        val tagKeystream = fscpChaCha20Block(subkey, 1, nonce)
        val tag = if (finalChunk) SECRETSTREAM_TAG_FINAL else SECRETSTREAM_TAG_MESSAGE
        val serviceByte = (tag xor (tagKeystream[0].toInt() and 0xFF)).toByte()
        val ciphertextOffset = streamOffset + 1
        var offset = 0
        var blockCounter = 2
        while (offset < chunkLength) {
            val block = fscpChaCha20Block(subkey, blockCounter, nonce)
            val take = minOf(chunkLength - offset, 64)
            for (index2 in 0 until take) {
                stream[ciphertextOffset + offset + index2] = (
                    plaintext[plainOffset + offset + index2].toInt() xor block[index2].toInt()
                    ).toByte()
            }
            offset += take
            blockCounter += 1
        }
        val macInput = ByteArray(
            64 + chunkLength + (chunkLength % 16) + 16,
        )
        macInput[0] = serviceByte
        System.arraycopy(tagKeystream, 1, macInput, 1, 63)
        System.arraycopy(stream, ciphertextOffset, macInput, 64, chunkLength)
        writeLe64(
            macInput,
            64 + chunkLength + (chunkLength % 16) + 8,
            64L + chunkLength.toLong(),
        )
        val mac = fscpPoly1305Mac(polyKey, macInput)
        stream[streamOffset] = serviceByte
        System.arraycopy(mac, 0, stream, ciphertextOffset + chunkLength, SECRETSTREAM_TAG_BYTES)
        for (index2 in 0 until 8) {
            inonce[index2] = (inonce[index2].toInt() xor mac[index2].toInt()).toByte()
        }
        counter += 1
        plainOffset += chunkLength
        streamOffset += 1 + chunkLength + SECRETSTREAM_TAG_BYTES
    }
    if (plainOffset != plaintext.size || streamOffset != stream.size) return null
    return FscpSealedMediaStream(
        stream = stream,
        encryption = FscpMediaEncryption.XChaCha20StreamV2(
            keyBase64Url = encodeFscpBase64Url(key),
            headerBase64Url = encodeFscpBase64Url(header),
            chunkSize = FSCP_MEDIA_STREAM_CHUNK_SIZE,
            size = plaintext.size.toLong(),
        ),
    )
}

private fun randomFscpBytes(size: Int): ByteArray = ByteArray(size).also(FSCP_MEDIA_RANDOM::nextBytes)

/** Canonical unpadded base64url used by the FSCP media descriptor. */
internal fun encodeFscpBase64Url(bytes: ByteArray): String =
    MediaBase64Url.encode(bytes)

/**
 * Opens a §11 `xchacha20-poly1305-stream` (libsodium
 * `crypto_secretstream_xchacha20poly1305`, byte-compatible with
 * `products/fscp/crates/fscp_crypto/src/v2/secretstream.rs`).
 */
internal fun fscpOpenMediaStreamV2(
    stream: ByteArray,
    encryption: FscpMediaEncryption.XChaCha20StreamV2,
): ByteArray? {
    if (encryption.chunkSize != FSCP_MEDIA_STREAM_CHUNK_SIZE) return null
    if (encryption.size < 0L || encryption.size > MAX_MEDIA_PLAIN_BYTES) return null
    val key = decodeFscpBase64Url(encryption.keyBase64Url) ?: return null
    if (key.size != SECRETSTREAM_KEY_BYTES) return null
    val header = decodeFscpBase64Url(encryption.headerBase64Url) ?: return null
    if (header.size != SECRETSTREAM_HEADER_BYTES) return null
    val chunkCount = maxOf(
        1L,
        (encryption.size + FSCP_MEDIA_STREAM_CHUNK_SIZE - 1) / FSCP_MEDIA_STREAM_CHUNK_SIZE,
    )
    val expectedLength = SECRETSTREAM_HEADER_BYTES.toLong() +
        encryption.size +
        SECRETSTREAM_ABYTES.toLong() * chunkCount
    if (stream.size.toLong() != expectedLength) return null
    for (index in 0 until SECRETSTREAM_HEADER_BYTES) {
        if (stream[index] != header[index]) return null
    }

    val subkey = fscpHChaCha20(key, header.copyOfRange(0, 16))
    var inonce = header.copyOfRange(16, SECRETSTREAM_HEADER_BYTES)
    var counter = 1
    val plainSize = encryption.size.toInt()
    val plain = ByteArray(plainSize)
    var plainOffset = 0
    var streamOffset = SECRETSTREAM_HEADER_BYTES
    val chunks = chunkCount.toInt()
    for (index in 0 until chunks) {
        val finalChunk = index == chunks - 1
        val chunkPlainLength = if (finalChunk) plainSize - plainOffset else FSCP_MEDIA_STREAM_CHUNK_SIZE
        val fragmentLength = chunkPlainLength + SECRETSTREAM_ABYTES
        if (streamOffset + fragmentLength > stream.size) return null
        val nonce = ByteArray(12)
        writeLe32(nonce, 0, counter)
        System.arraycopy(inonce, 0, nonce, 4, 8)
        val block0 = fscpChaCha20Block(subkey, 0, nonce)
        val polyKey = block0.copyOfRange(0, 32)
        val tagKeystream = fscpChaCha20Block(subkey, 1, nonce)
        val serviceByte = stream[streamOffset]
        val ciphertextOffset = streamOffset + 1
        val tagOffset = ciphertextOffset + chunkPlainLength
        val macInput = ByteArray(
            64 + chunkPlainLength + (chunkPlainLength % 16) + 16,
        )
        macInput[0] = serviceByte
        System.arraycopy(tagKeystream, 1, macInput, 1, 63)
        System.arraycopy(stream, ciphertextOffset, macInput, 64, chunkPlainLength)
        writeLe64(
            macInput,
            64 + chunkPlainLength + (chunkPlainLength % 16) + 8,
            64L + chunkPlainLength.toLong(),
        )
        val mac = fscpPoly1305Mac(polyKey, macInput)
        var difference = 0
        for (index2 in 0 until SECRETSTREAM_TAG_BYTES) {
            difference = difference or (mac[index2].toInt() xor stream[tagOffset + index2].toInt())
        }
        if (difference != 0) return null
        val tag = (serviceByte.toInt() and 0xFF) xor (tagKeystream[0].toInt() and 0xFF)
        val expectedTag = if (finalChunk) SECRETSTREAM_TAG_FINAL else SECRETSTREAM_TAG_MESSAGE
        if (tag != expectedTag) return null

        var offset = 0
        var blockCounter = 2
        while (offset < chunkPlainLength) {
            val block = fscpChaCha20Block(subkey, blockCounter, nonce)
            val take = minOf(chunkPlainLength - offset, 64)
            for (index2 in 0 until take) {
                plain[plainOffset + offset + index2] = (
                    stream[ciphertextOffset + offset + index2].toInt() xor block[index2].toInt()
                    ).toByte()
            }
            offset += take
            blockCounter += 1
        }
        plainOffset += chunkPlainLength
        streamOffset += fragmentLength
        for (index2 in 0 until 8) {
            inonce[index2] = (inonce[index2].toInt() xor mac[index2].toInt()).toByte()
        }
        counter += 1
    }
    return if (plainOffset == plainSize && streamOffset == stream.size) plain else null
}

/** HChaCha20 (libsodium secretstream subkey derivation). */
internal fun fscpHChaCha20(key: ByteArray, input16: ByteArray): ByteArray {
    require(key.size == SECRETSTREAM_KEY_BYTES)
    require(input16.size == 16)
    val state = IntArray(16)
    for (index in 0 until 4) state[index] = CHACHA20_SIGMA[index]
    for (index in 0 until 8) state[4 + index] = readLe32(key, index * 4)
    for (index in 0 until 4) state[12 + index] = readLe32(input16, index * 4)
    repeat(10) { chachaDoubleRound(state) }
    val output = ByteArray(32)
    val words = intArrayOf(0, 1, 2, 3, 12, 13, 14, 15)
    for (index in words.indices) writeLe32(output, index * 4, state[words[index]])
    return output
}

private fun fscpChaCha20Block(key: ByteArray, counter: Int, nonce: ByteArray): ByteArray {
    val state = IntArray(16)
    for (index in 0 until 4) state[index] = CHACHA20_SIGMA[index]
    for (index in 0 until 8) state[4 + index] = readLe32(key, index * 4)
    state[12] = counter
    for (index in 0 until 3) state[13 + index] = readLe32(nonce, index * 4)
    val initial = state.copyOf()
    repeat(10) { chachaDoubleRound(state) }
    val output = ByteArray(64)
    for (index in 0 until 16) {
        writeLe32(output, index * 4, state[index] + initial[index])
    }
    return output
}

private fun chachaDoubleRound(state: IntArray) {
    chachaQuarterRound(state, 0, 4, 8, 12)
    chachaQuarterRound(state, 1, 5, 9, 13)
    chachaQuarterRound(state, 2, 6, 10, 14)
    chachaQuarterRound(state, 3, 7, 11, 15)
    chachaQuarterRound(state, 0, 5, 10, 15)
    chachaQuarterRound(state, 1, 6, 11, 12)
    chachaQuarterRound(state, 2, 7, 8, 13)
    chachaQuarterRound(state, 3, 4, 9, 14)
}

private fun chachaQuarterRound(state: IntArray, a: Int, b: Int, c: Int, d: Int) {
    state[a] += state[b]
    state[d] = Integer.rotateLeft(state[d] xor state[a], 16)
    state[c] += state[d]
    state[b] = Integer.rotateLeft(state[b] xor state[c], 12)
    state[a] += state[b]
    state[d] = Integer.rotateLeft(state[d] xor state[a], 8)
    state[c] += state[d]
    state[b] = Integer.rotateLeft(state[b] xor state[c], 7)
}

private fun fscpPoly1305Mac(key: ByteArray, message: ByteArray): ByteArray {
    val mac = Poly1305()
    mac.init(KeyParameter(key))
    mac.update(message, 0, message.size)
    val output = ByteArray(SECRETSTREAM_TAG_BYTES)
    mac.doFinal(output, 0)
    return output
}

internal fun decodeFscpBase64Url(value: String): ByteArray? {
    val trimmed = value.trim()
    if (trimmed.isEmpty() || trimmed.length > MAX_MEDIA_BASE64_CHARS) return null
    val unpadded = trimmed.trimEnd('=')
    if (unpadded.isEmpty()) return null
    for (character in unpadded) {
        val allowed = character in 'A'..'Z' ||
            character in 'a'..'z' ||
            character in '0'..'9' ||
            character == '-' ||
            character == '_'
        if (!allowed) return null
    }
    return try {
        MediaBase64Url.decode(unpadded)
    } catch (_: IllegalArgumentException) {
        null
    }
}

private fun readLe32(bytes: ByteArray, offset: Int): Int =
    (bytes[offset].toInt() and 0xFF) or
        ((bytes[offset + 1].toInt() and 0xFF) shl 8) or
        ((bytes[offset + 2].toInt() and 0xFF) shl 16) or
        ((bytes[offset + 3].toInt() and 0xFF) shl 24)

private fun writeLe32(bytes: ByteArray, offset: Int, value: Int) {
    bytes[offset] = (value and 0xFF).toByte()
    bytes[offset + 1] = ((value ushr 8) and 0xFF).toByte()
    bytes[offset + 2] = ((value ushr 16) and 0xFF).toByte()
    bytes[offset + 3] = ((value ushr 24) and 0xFF).toByte()
}

private fun writeLe64(bytes: ByteArray, offset: Int, value: Long) {
    for (index in 0 until 8) {
        bytes[offset + index] = ((value ushr (index * 8)) and 0xFF).toByte()
    }
}
