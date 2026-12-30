package social.flora.platform.media

import java.lang.reflect.Modifier
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FrcITest {
    @Test
    fun `native library is unavailable on the plain jvm classpath`() {
        assertFalse(FrcI.isAvailable())
    }

    @Test
    fun `every frc operation degrades to unavailable without throwing`() {
        assertTrue(FrcI.encodeFile("/tmp/a.png", "/tmp/a.fri", 85) is FrcIOutcome.Unavailable)
        assertTrue(FrcI.decodeFile("/tmp/a.fri", "/tmp/a.png") is FrcIOutcome.Unavailable)
        assertTrue(
            FrcI.decodeFileScaled("/tmp/a.fri", "/tmp/a.jpg", 1024, 85) is FrcIOutcome.Unavailable,
        )
        assertTrue(FrcI.readInfo("/tmp/a.fri") is FrcIOutcome.Unavailable)
    }

    @Test
    fun `native bridge keeps the jni package class and method names`() {
        val type = Class.forName("expo.modules.florafrci.FloraFrcINative")
        val nativeNames = type.declaredMethods
            .filter { Modifier.isNative(it.modifiers) }
            .map { it.name }
            .toSet()
        assertEquals(
            setOf("encodeFile", "decodeFile", "decodeFileScaled", "readInfo"),
            nativeNames,
        )
    }

    @Test
    fun `frc info and outcome carry typed values`() {
        val info = FrcIInfo(width = 1024, height = 768)
        assertTrue(info.width == 1024 && info.height == 768)
        val success: FrcIOutcome<DecodedImageFormat> = FrcIOutcome.Success(DecodedImageFormat.PNG)
        assertTrue(success is FrcIOutcome.Success)
        val failure: FrcIOutcome<Unit> = FrcIOutcome.Failure(-3, "codec error")
        assertTrue(failure is FrcIOutcome.Failure)
    }
}
