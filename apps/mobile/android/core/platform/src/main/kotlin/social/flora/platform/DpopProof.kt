package social.flora.platform

import java.net.URI
import java.util.UUID
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * RFC 9449 DPoP proof assembly (`typ=dpop+jwt`, `alg=ES256`, `htm`/`htu`/`iat`/`jti`/`ath`).
 *
 * Mirrors `apps/mobile/modules/flora_dpop/src/index.ts` and `flora_auth::dpop::normalize_htu`.
 * Pure helpers stay here so proof building is JVM-testable; the Android keystore signer lives
 * in [FloraDpop].
 */
internal object DpopProof {
    const val PROOF_TYP = "dpop+jwt"
    const val PROOF_ALG = "ES256"
    const val PROOF_CURVE = "P-256"

    private const val COORDINATE_LENGTH = 32
    private const val BASE64_URL_ALPHABET =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"

    fun normalizeMethod(raw: String): String? {
        val method = raw.trim().uppercase()
        if (method.isEmpty() || !method.all { it in 'A'..'Z' }) {
            return null
        }
        return method
    }

    /**
     * Keeps scheme, host, port and path, drops query and fragment, lowercases the scheme and
     * authority and omits the default port of the scheme (`flora_auth::dpop::normalize_htu`).
     */
    fun normalizeHtu(raw: String): String? {
        val withoutFragment = raw.substringBefore('#').trim()
        if (withoutFragment.isEmpty()) {
            return null
        }
        val uri = try {
            URI(withoutFragment)
        } catch (_: Exception) {
            return null
        }
        val scheme = uri.scheme?.lowercase() ?: return null
        if (scheme != "http" && scheme != "https") {
            return null
        }
        if (uri.host == null) {
            return null
        }
        val authority = uri.rawAuthority ?: return null
        if (authority.isEmpty() || authority.contains('@')) {
            return null
        }
        val port = uri.port
        if (port != -1 && (port < 1 || port > 65535)) {
            return null
        }
        var authorityText = authority.lowercase()
        val defaultPort = if (scheme == "https") 443 else 80
        if (port == defaultPort) {
            val suffix = ":$port"
            if (authorityText.endsWith(suffix)) {
                authorityText = authorityText.dropLast(suffix.length)
            }
        }
        var path = uri.rawPath ?: ""
        if (path.isEmpty()) {
            path = "/"
        }
        return "$scheme://$authorityText$path"
    }

    fun isValidRelativePath(pathAndQuery: String): Boolean {
        if (pathAndQuery.isEmpty() || !pathAndQuery.startsWith("/") || pathAndQuery.startsWith("//")) {
            return false
        }
        return pathAndQuery.none {
            it.isWhitespace() || it.isISOControl() || it == '\\' || it == '#'
        }
    }

    fun base64UrlDecode(value: String): ByteArray? {
        if (value.length % 4 == 1) {
            return null
        }
        val output = ByteArray((value.length * 3) / 4)
        var buffer = 0
        var bits = 0
        var offset = 0
        for (char in value) {
            val digit = BASE64_URL_ALPHABET.indexOf(char)
            if (digit < 0) {
                return null
            }
            buffer = (buffer shl 6) or digit
            bits += 6
            if (bits >= 8) {
                bits -= 8
                output[offset] = ((buffer shr bits) and 0xFF).toByte()
                offset += 1
            }
        }
        if (bits > 0 && (buffer and ((1 shl bits) - 1)) != 0) {
            return null
        }
        return output.copyOf(offset)
    }

    /** Converts an X9.62 DER ECDSA signature into the 64-byte R || S JWS form (ES256). */
    fun derEcdsaToJose(der: ByteArray): ByteArray? {
        val cursor = intArrayOf(0)
        fun readByte(): Int {
            val index = cursor[0]
            if (index >= der.size) {
                return -1
            }
            cursor[0] = index + 1
            return der[index].toInt() and 0xFF
        }

        fun readLength(): Int? {
            val first = readByte()
            if (first < 0) {
                return null
            }
            if (first < 0x80) {
                return first
            }
            val count = first and 0x7F
            if (count == 0 || count > 2) {
                return null
            }
            var length = 0
            repeat(count) {
                val byte = readByte()
                if (byte < 0) {
                    return null
                }
                length = (length shl 8) or byte
            }
            return length
        }

        fun readInteger(): ByteArray? {
            if (readByte() != 0x02) {
                return null
            }
            val length = readLength() ?: return null
            if (length == 0 || cursor[0] + length > der.size) {
                return null
            }
            var start = cursor[0]
            val end = start + length
            cursor[0] = end
            if ((der[start].toInt() and 0xFF) == 0) {
                if (length == 1 || (der[start + 1].toInt() and 0x80) == 0) {
                    return null
                }
                start += 1
            } else if ((der[start].toInt() and 0x80) != 0) {
                return null
            }
            val significant = end - start
            if (significant <= 0 || significant > COORDINATE_LENGTH) {
                return null
            }
            val coordinate = ByteArray(COORDINATE_LENGTH)
            System.arraycopy(der, start, coordinate, COORDINATE_LENGTH - significant, significant)
            return coordinate
        }

        if (readByte() != 0x30) {
            return null
        }
        val sequenceLength = readLength() ?: return null
        if (cursor[0] + sequenceLength != der.size) {
            return null
        }
        val r = readInteger() ?: return null
        val s = readInteger() ?: return null
        if (cursor[0] != der.size) {
            return null
        }
        return r + s
    }

    /**
     * Builds one compact proof over the exact method/path. Returns `null` when the request
     * cannot be normalized or the signer is unavailable (the header is then omitted).
     */
    fun buildProof(
        method: String,
        pathAndQuery: String,
        origin: String,
        accessToken: String?,
        publicKey: DpopPublicKey,
        sign: (String) -> String?,
        nowSeconds: Long = System.currentTimeMillis() / 1000L,
        jti: String = UUID.randomUUID().toString(),
    ): String? {
        val htm = normalizeMethod(method) ?: return null
        if (!isValidRelativePath(pathAndQuery)) {
            return null
        }
        val htu = normalizeHtu(origin.trimEnd('/') + pathAndQuery) ?: return null
        val token = accessToken?.takeIf { it.isNotEmpty() }
        val ath = try {
            token?.let { FloraDpop.accessTokenHash(it) }
        } catch (_: Exception) {
            return null
        }
        val header = buildJsonObject {
            put("typ", PROOF_TYP)
            put("alg", PROOF_ALG)
            put("jwk", buildJsonObject {
                put("kty", "EC")
                put("crv", PROOF_CURVE)
                put("x", publicKey.x)
                put("y", publicKey.y)
            })
        }
        val payload = buildJsonObject {
            put("htm", htm)
            put("htu", htu)
            put("iat", nowSeconds)
            put("jti", jti)
            if (ath != null) {
                put("ath", ath)
            }
        }
        val signingInput = FloraDpop.encodeBase64Url(header.toString().toByteArray(Charsets.UTF_8)) +
            "." + FloraDpop.encodeBase64Url(payload.toString().toByteArray(Charsets.UTF_8))
        val signatureDer = sign(signingInput) ?: return null
        val der = base64UrlDecode(signatureDer) ?: return null
        val jose = derEcdsaToJose(der) ?: return null
        return "$signingInput.${FloraDpop.encodeBase64Url(jose)}"
    }
}
