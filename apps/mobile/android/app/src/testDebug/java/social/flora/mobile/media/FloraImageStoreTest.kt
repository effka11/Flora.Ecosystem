package social.flora.mobile.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FloraImageStoreTest {
    @Test
    fun `canonical media uuid accepts only lowercase canonical uuids`() {
        val uuid = "01a2bc65-862d-7273-a383-c99e75d4a77a"
        assertEquals(uuid, canonicalFloraMediaUuid(uuid))
        assertEquals(uuid, canonicalFloraMediaUuid(" 01A2BC65-862D-7273-A383-C99E75D4A77A "))
        assertNull(canonicalFloraMediaUuid(null))
        assertNull(canonicalFloraMediaUuid(""))
        assertNull(canonicalFloraMediaUuid("not-a-uuid"))
        assertNull(canonicalFloraMediaUuid("../$uuid"))
        assertNull(canonicalFloraMediaUuid("$uuid/extra"))
    }

    @Test
    fun `media paths target the authenticated endpoints`() {
        val uuid = "01a2bc65-862d-7273-a383-c99e75d4a77a"
        assertEquals("/api/auth/posts/images/$uuid?fmt=fri", postImagePathAndQuery(uuid))
        assertEquals("/api/auth/avatar/$uuid?fmt=fri", avatarImagePathAndQuery(uuid))
        assertEquals("/api/messaging/image-assets/$uuid", messageImageAssetPath(uuid))
    }
}
