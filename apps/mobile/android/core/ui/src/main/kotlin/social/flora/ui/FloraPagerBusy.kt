package social.flora.ui

/**
 * Shared touch/pager/strip busy bookkeeping reported into [FloraActivity] so
 * horizontal pagers mirror the RN `usePagerBusyFlags` contract.
 */
class FloraPagerBusyState(private val owner: Any) {
    private var touchCount = 0
    private var pagerMotion = false
    private var stripMotion = false

    fun touchBegin() {
        touchCount += 1
        publish()
    }

    fun stripTouchBegin() {
        touchCount += 1
        stripMotion = false
        publish()
    }

    fun touchFinalize() {
        touchCount = (touchCount - 1).coerceAtLeast(0)
        publish()
    }

    fun setPagerMotion(active: Boolean) {
        if (pagerMotion == active) return
        pagerMotion = active
        publish()
    }

    fun setStripMotion(active: Boolean) {
        if (stripMotion == active) return
        stripMotion = active
        publish()
    }

    private fun publish() {
        FloraActivity.setPagerBusy(
            owner = owner,
            touch = touchCount > 0,
            pager = pagerMotion,
            strip = stripMotion,
        )
    }
}
