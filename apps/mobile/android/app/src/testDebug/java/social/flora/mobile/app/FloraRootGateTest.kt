package social.flora.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FloraSessionState
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

class FloraRootGateTest {

    @Test
    fun `loading hides every route behind the spinner`() {
        assertNull(sessionGateRoute(FloraRoute.FEED, FloraSessionState.Loading))
        assertNull(sessionGateRoute(FloraRoute(FloraSurface.LOGIN), FloraSessionState.Loading))
    }

    @Test
    fun `signed out routes land on login unless an auth surface is active`() {
        assertEquals(
            FloraRoute(FloraSurface.LOGIN),
            sessionGateRoute(FloraRoute.FEED, FloraSessionState.SignedOut),
        )
        assertEquals(
            FloraRoute(FloraSurface.REGISTER),
            sessionGateRoute(FloraRoute(FloraSurface.REGISTER), FloraSessionState.SignedOut),
        )
        assertEquals(
            FloraRoute(FloraSurface.COMPLETE_PROFILE),
            sessionGateRoute(
                FloraRoute(FloraSurface.COMPLETE_PROFILE),
                FloraSessionState.SignedOut,
            ),
        )
        assertEquals(
            FloraRoute(FloraSurface.LOGIN),
            sessionGateRoute(
                FloraRoute(FloraSurface.FEED),
                FloraSessionState.TwoFactorPending("bad code"),
            ),
        )
        assertEquals(
            FloraRoute(FloraSurface.LOGIN),
            sessionGateRoute(FloraRoute.FEED, FloraSessionState.Blocked()),
        )
    }

    @Test
    fun `authenticated renders the navigator route or requires profile completion`() {
        val thread = FloraRoute(
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        assertEquals(
            thread,
            sessionGateRoute(
                thread,
                FloraSessionState.Authenticated(
                    expiresAtMs = 1000L,
                    requiresProfileCompletion = false,
                    twoFactorEnabled = true,
                ),
            ),
        )
        assertEquals(
            FloraRoute(FloraSurface.COMPLETE_PROFILE),
            sessionGateRoute(
                FloraRoute.FEED,
                FloraSessionState.Authenticated(requiresProfileCompletion = true),
            ),
        )
    }

    @Test
    fun `upgrade required always lands on its surface`() {
        assertEquals(
            FloraRoute(FloraSurface.UPGRADE_REQUIRED),
            sessionGateRoute(FloraRoute.FEED, FloraSessionState.UpgradeRequired),
        )
    }

    @Test
    fun `session end resets only after an authenticated session`() {
        assertTrue(sessionEnded(true, FloraSessionState.SignedOut))
        assertTrue(sessionEnded(true, FloraSessionState.Blocked()))
        assertTrue(sessionEnded(true, FloraSessionState.UpgradeRequired))
        assertFalse(sessionEnded(false, FloraSessionState.SignedOut))
        assertFalse(sessionEnded(true, FloraSessionState.Authenticated()))
        assertFalse(sessionEnded(true, FloraSessionState.Loading))
    }

    @Test
    fun `status labels are stable for placeholder text`() {
        assertEquals("loading", FloraSessionState.Loading.statusLabel())
        assertEquals("signed_out", FloraSessionState.SignedOut.statusLabel())
        assertEquals("two_factor_pending", FloraSessionState.TwoFactorPending().statusLabel())
        assertEquals("authenticated", FloraSessionState.Authenticated().statusLabel())
        assertEquals("blocked", FloraSessionState.Blocked().statusLabel())
        assertEquals("upgrade_required", FloraSessionState.UpgradeRequired.statusLabel())
    }
}
