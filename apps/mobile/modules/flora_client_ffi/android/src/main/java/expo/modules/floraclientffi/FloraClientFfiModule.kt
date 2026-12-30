package expo.modules.floraclientffi

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

/**
 * Expo bridge over the `flora-client-ffi` C ABI (`documents/security/ffi_abi.md`).
 *
 * The module owns exactly one poll thread and forwards the ABI verbatim: kinds, payloads,
 * request ids and status codes come from `flora-client-bridge-contracts` and are never
 * reinterpreted here. No token, key or raw state crosses this surface — the ABI is token-free.
 */
class FloraClientFfiModule : Module() {
  private var poller: FloraClientFfiPoller? = null

  override fun definition() = ModuleDefinition {
    Name("FloraClientFfi")

    Events("onFfiEvent")

    OnCreate {
      ensureStateStore()
    }

    OnDestroy {
      poller?.stop()
      poller = null
    }

    Function("isAvailable") {
      ensureStateStore()
      FloraClientFfiNative.available()
    }

    Function("abiVersion") {
      FloraClientFfiNative.flora_ffi_abi_version()
    }

    Function("subscribe") { kindMask: Int ->
      ensureStateStore()
      val current = poller ?: FloraClientFfiPoller { frames -> emitFrames(frames) }.also { poller = it }
      current.start(kindMask)
    }

    Function("unsubscribe") { subscriptionId: Double ->
      val current = poller
      if (current != null && current.subscriptionId == safeRequestId(subscriptionId)) {
        current.stop()
        poller = null
      }
    }

    Function("pollEvents") {
      val frames = poller?.drainNow()
      if (frames == null) emptyList<Map<String, Any?>>() else frameMaps(frames)
    }

    Function("command") { kind: Int, requestId: Double, payload: String? ->
      ensureStateStore()
      FloraClientFfiNative.flora_ffi_command(
        kind,
        safeRequestId(requestId),
        payload?.toByteArray(Charsets.UTF_8),
      )
    }

    Function("cancel") { requestId: Double ->
      FloraClientFfiNative.flora_ffi_cancel(safeRequestId(requestId))
    }
  }

  private fun ensureStateStore() {
    if (FloraClientStateStore.isConfigured()) {
      return
    }
    val context = appContext.reactContext?.applicationContext ?: return
    FloraClientStateStore.configure(context)
  }

  /**
   * `sendEvent` is marshalled to the JS runtime by expo-modules-core
   * (`JNIUtils.emitEvent` -> `jsInvoker->invokeAsync`), so the poll thread may call it directly.
   */
  private fun emitFrames(frames: List<FloraClientFfiFrame>) {
    sendEvent("onFfiEvent", mapOf("events" to frameMaps(frames)))
  }

  /** Numbers only: the bridge contract keeps every counter inside the JS safe-integer range. */
  private fun frameMaps(frames: List<FloraClientFfiFrame>): List<Map<String, Any?>> =
    frames.map {
      mapOf(
        "kind" to it.kind,
        "generation" to it.generation.toDouble(),
        "payloadVersion" to it.payloadVersion,
        "payload" to it.payload,
      )
    }

  private fun safeRequestId(requestId: Double): Long {
    require(
      requestId >= 0.0 &&
        requestId <= MAX_SAFE_REQUEST_ID &&
        requestId % 1.0 == 0.0,
    ) {
      "flora-client-ffi: requestId $requestId is not a non-negative safe integer"
    }
    return requestId.toLong()
  }

  private companion object {
    const val MAX_SAFE_REQUEST_ID = 9_007_199_254_740_991.0
  }
}
