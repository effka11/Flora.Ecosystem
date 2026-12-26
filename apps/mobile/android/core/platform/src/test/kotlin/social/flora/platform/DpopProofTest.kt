package social.flora.platform

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DpopProofTest {
    private val simpleDer = byteArrayOf(
        0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x02,
    )

    @Test
    fun `normalizeHtu mirrors the rust normalizer`() {
        assertEquals(
            "https://api.flora-s.net/api/feed",
            DpopProof.normalizeHtu("HTTPS://API.Flora-S.net:443/api/feed?page=2#top"),
        )
        assertEquals(
            "http://localhost:8080/x",
            DpopProof.normalizeHtu("http://localhost:8080/x?y=1"),
        )
        assertEquals("https://host/", DpopProof.normalizeHtu("https://host:443"))
        assertEquals("http://host/", DpopProof.normalizeHtu("http://host:80/"))
        assertEquals("http://host/x", DpopProof.normalizeHtu("http://host/x#frag"))
        assertNull(DpopProof.normalizeHtu("ftp://host/x"))
        assertNull(DpopProof.normalizeHtu("/api/feed"))
        assertNull(DpopProof.normalizeHtu("https://user:pass@host/x"))
        assertNull(DpopProof.normalizeHtu("https://host:abc/x"))
        assertNull(DpopProof.normalizeHtu("not a url"))
        assertNull(DpopProof.normalizeHtu(""))
    }

    @Test
    fun `der signature converts to 64 byte jose form`() {
        val jose = requireNotNull(DpopProof.derEcdsaToJose(simpleDer))
        assertEquals(64, jose.size)
        assertEquals(1.toByte(), jose[31])
        assertEquals(2.toByte(), jose[63])
        for (index in 0 until 31) {
            assertEquals(0.toByte(), jose[index])
        }

        val padded = byteArrayOf(
            0x30, 0x07, 0x02, 0x02, 0x00, 0x80.toByte(), 0x02, 0x01, 0x7F,
        )
        val paddedJose = requireNotNull(DpopProof.derEcdsaToJose(padded))
        assertEquals(0x80.toByte(), paddedJose[31])
        assertEquals(0x7F.toByte(), paddedJose[63])
    }

    @Test
    fun `malformed der signatures are rejected`() {
        assertNull(DpopProof.derEcdsaToJose(ByteArray(0)))
        assertNull(
            DpopProof.derEcdsaToJose(
                byteArrayOf(0x30, 0x06, 0x02, 0x01, 0x80.toByte(), 0x02, 0x01, 0x02),
            ),
        )
        assertNull(DpopProof.derEcdsaToJose(simpleDer + 0x00))
        assertNull(
            DpopProof.derEcdsaToJose(
                byteArrayOf(0x30, 0x07, 0x02, 0x02, 0x00, 0x7F, 0x02, 0x01, 0x02),
            ),
        )
    }

    @Test
    fun `base64UrlEncode and decode round trip`() {
        val bytes = ByteArray(37) { (it * 7).toByte() }
        val encoded = FloraDpop.encodeBase64Url(bytes)
        assertArrayEquals(bytes, DpopProof.base64UrlDecode(encoded))
        assertEquals("aGVsbG8", FloraDpop.encodeBase64Url("hello".toByteArray()))
        assertNull(DpopProof.base64UrlDecode("a+b/"))
        assertNull(DpopProof.base64UrlDecode("a"))
    }

    @Test
    fun `buildProof produces a compact dpop jwt`() {
        val publicKey = DpopPublicKey(x = "eA", y = "eQ")
        val proof = requireNotNull(
            DpopProof.buildProof(
                method = "post",
                pathAndQuery = "/api/feed?x=1",
                origin = "HTTPS://API.Flora-S.net:443",
                accessToken = "access_token",
                publicKey = publicKey,
                sign = { FloraDpop.encodeBase64Url(simpleDer) },
                nowSeconds = 1_700_000_000L,
                jti = "test-jti",
            ),
        )
        val parts = proof.split(".")
        assertEquals(3, parts.size)

        val header = Json.parseToJsonElement(
            String(requireNotNull(DpopProof.base64UrlDecode(parts[0])), Charsets.UTF_8),
        ).jsonObject
        assertEquals("dpop+jwt", header.getValue("typ").jsonPrimitive.content)
        assertEquals("ES256", header.getValue("alg").jsonPrimitive.content)
        val jwk = header.getValue("jwk").jsonObject
        assertEquals("EC", jwk.getValue("kty").jsonPrimitive.content)
        assertEquals("P-256", jwk.getValue("crv").jsonPrimitive.content)
        assertEquals("eA", jwk.getValue("x").jsonPrimitive.content)
        assertEquals("eQ", jwk.getValue("y").jsonPrimitive.content)

        val payload = Json.parseToJsonElement(
            String(requireNotNull(DpopProof.base64UrlDecode(parts[1])), Charsets.UTF_8),
        ).jsonObject
        assertEquals("POST", payload.getValue("htm").jsonPrimitive.content)
        assertEquals("https://api.flora-s.net/api/feed", payload.getValue("htu").jsonPrimitive.content)
        assertEquals(1_700_000_000L, payload.getValue("iat").jsonPrimitive.longOrNull)
        assertEquals("test-jti", payload.getValue("jti").jsonPrimitive.content)
        assertEquals(
            "hrOQHuo3oE6FR82RIiX1SNLgqSB4iHaCzoMaQzBy-dE",
            payload.getValue("ath").jsonPrimitive.content,
        )
        assertTrue(payload.containsKey("ath"))

        val signature = requireNotNull(DpopProof.base64UrlDecode(parts[2]))
        assertEquals(64, signature.size)
        assertEquals(1.toByte(), signature[31])
        assertEquals(2.toByte(), signature[63])
    }

    @Test
    fun `buildProof omits ath without access token and fails closed on bad input`() {
        val withoutToken = requireNotNull(
            DpopProof.buildProof(
                method = "GET",
                pathAndQuery = "/api/auth/me",
                origin = "http://localhost:5290",
                accessToken = null,
                publicKey = DpopPublicKey("eA", "eQ"),
                sign = { FloraDpop.encodeBase64Url(simpleDer) },
                nowSeconds = 10L,
                jti = "jti",
            ),
        )
        val payload = Json.parseToJsonElement(
            String(
                requireNotNull(DpopProof.base64UrlDecode(withoutToken.split(".")[1])),
                Charsets.UTF_8,
            ),
        ).jsonObject
        assertFalse(payload.containsKey("ath"))
        assertEquals("http://localhost:5290/api/auth/me", payload.getValue("htu").jsonPrimitive.content)

        val emptyToken = DpopProof.buildProof(
            method = "GET",
            pathAndQuery = "/api/auth/me",
            origin = "http://localhost:5290",
            accessToken = "",
            publicKey = DpopPublicKey("eA", "eQ"),
            sign = { FloraDpop.encodeBase64Url(simpleDer) },
            nowSeconds = 10L,
            jti = "jti",
        )
        val emptyPayload = Json.parseToJsonElement(
            String(
                requireNotNull(DpopProof.base64UrlDecode(requireNotNull(emptyToken).split(".")[1])),
                Charsets.UTF_8,
            ),
        ).jsonObject
        assertFalse(emptyPayload.containsKey("ath"))

        assertNull(
            DpopProof.buildProof(
                method = "GET",
                pathAndQuery = "api/auth/me",
                origin = "http://localhost:5290",
                accessToken = null,
                publicKey = DpopPublicKey("eA", "eQ"),
                sign = { FloraDpop.encodeBase64Url(simpleDer) },
            ),
        )
        assertNull(
            DpopProof.buildProof(
                method = "GET",
                pathAndQuery = "//evil.example/x",
                origin = "http://localhost:5290",
                accessToken = null,
                publicKey = DpopPublicKey("eA", "eQ"),
                sign = { FloraDpop.encodeBase64Url(simpleDer) },
            ),
        )
        assertNull(
            DpopProof.buildProof(
                method = " ",
                pathAndQuery = "/x",
                origin = "http://localhost:5290",
                accessToken = null,
                publicKey = DpopPublicKey("eA", "eQ"),
                sign = { FloraDpop.encodeBase64Url(simpleDer) },
            ),
        )
        assertNull(
            DpopProof.buildProof(
                method = "GET",
                pathAndQuery = "/x",
                origin = "http://localhost:5290",
                accessToken = null,
                publicKey = DpopPublicKey("eA", "eQ"),
                sign = { null },
            ),
        )
    }
}
