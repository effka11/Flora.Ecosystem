package social.flora.mobile.preload

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class IdleStageRetryGateTest {
    @Test fun failedStageWaitsForTheDefaultRetryWindow() {
        val gate = IdleStageRetryGate()
        assertTrue(gate.canAttempt(IdleTabStage.MESSAGES, 1_000))
        gate.onFailure(IdleTabStage.MESSAGES, 1_000)
        assertFalse(gate.canAttempt(IdleTabStage.MESSAGES, 15_999))
        assertTrue(gate.canAttempt(IdleTabStage.MESSAGES, 16_000))
        assertTrue(gate.canAttempt(IdleTabStage.PROFILE, 1_000))
    }

    @Test fun successAndResetClearTheRetryWindow() {
        val gate = IdleStageRetryGate()
        gate.onFailure(IdleTabStage.MUSIC, 0)
        gate.onSuccess(IdleTabStage.MUSIC)
        assertTrue(gate.canAttempt(IdleTabStage.MUSIC, 0))

        gate.onFailure(IdleTabStage.PEOPLE, 0)
        gate.reset()
        assertTrue(gate.canAttempt(IdleTabStage.PEOPLE, 0))
    }
}
