import {
  connectSignalsStream,
  dispatchSignalsSseEvent,
  type ConnectSignalsStreamOptions,
  type SignalsStreamHandle,
} from "@flora/client-core/signals";

/**
 * Browser transport cutover (P3-1b-2): drive the signals stream through the Rust transport core
 * (`flora-client-web`, `core` wasm profile) and keep every parser in TypeScript.
 *
 * The wasm module performs one attempt at a time — `fetch`, UTF-8 decoding, SSE framing, backoff
 * and telemetry live in the Rust core — and hands back `(eventName, dataJson)` pairs, so
 * `dispatchSignalsSseEvent` stays the single event model. The shell owns the token: `getAuthorization`
 * is read before every attempt (the Rust core is token-free by design).
 *
 * Rollback is one flag. With `NEXT_PUBLIC_FLORA_REALTIME_WASM` unset the legacy TS stream runs; with
 * the flag set but the artifact missing, `connectSignalsStreamAuto` starts the legacy stream instead
 * of leaving the dashboard without realtime.
 */

/** Env flag: `1` routes the signals stream through the wasm core. */
export function isRealtimeWasmEnabled(
  flag: string | undefined = process.env.NEXT_PUBLIC_FLORA_REALTIME_WASM,
): boolean {
  return flag === "1";
}

/** Static path of the artifact produced by `scripts/build-flora-client-wasm.ts`. */
export const REALTIME_WASM_MODULE_PATH = "/flora-client/flora_client_web.js";

/** Reconnect delay when the attempt fails outside the Rust classifier (a JS-level throw). */
const FALLBACK_RECONNECT_MS = 1_000;

/** Cap of the JS-level backoff, matching `Math.min(30_000, …)` in `connectSignalsStream`. */
const MAX_FALLBACK_RECONNECT_MS = 30_000;

/** The subset of the generated `SignalsCore` binding this client calls. */
export type SignalsCoreWasm = {
  setBaseUrl(baseUrl?: string): void;
  setAuthorization(authorization?: string): void;
  runAttempt(onEvent: (eventName: string, dataJson: string) => void): Promise<string>;
};

type WasmGlue = {
  default: (input?: string | URL) => Promise<unknown>;
  SignalsCore: new () => SignalsCoreWasm;
};

/**
 * Outcome the Rust core reports after one attempt (`flora-client-web/src/web/outcome.rs`).
 */
export type WasmAttemptOutcome =
  | { kind: "reconnect"; attempt: number; afterMs: number; resync: boolean }
  | { kind: "fatal"; class: string }
  | { kind: "unknown" };

/** Parse the outcome JSON without trusting its shape. */
export function parseWasmAttemptOutcome(raw: string): WasmAttemptOutcome | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
  const outcome = parsed as Record<string, unknown>;
  if (outcome.kind === "reconnect") {
    const { attempt, afterMs, resync } = outcome;
    if (
      typeof attempt === "number" &&
      Number.isFinite(attempt) &&
      typeof afterMs === "number" &&
      Number.isFinite(afterMs) &&
      typeof resync === "boolean"
    ) {
      return { kind: "reconnect", attempt, afterMs, resync };
    }
    return null;
  }
  if (outcome.kind === "fatal") {
    return typeof outcome.class === "string"
      ? { kind: "fatal", class: outcome.class }
      : null;
  }
  return { kind: "unknown" };
}

/**
 * Load and instantiate the wasm glue module.
 *
 * Returns `null` when the artifact is absent, when wasm instantiation fails, or when there is no
 * browser `Window` (the Rust adapters need `fetch`/`crypto`/`console`). `webpackIgnore` keeps the
 * URL out of the bundle: the file is served from `public/` as-is.
 */
export async function loadSignalsCore(): Promise<SignalsCoreWasm | null> {
  try {
    const modulePath: string = REALTIME_WASM_MODULE_PATH;
    const glue = (await import(/* webpackIgnore: true */ modulePath)) as WasmGlue;
    await glue.default();
    return new glue.SignalsCore();
  } catch {
    return null;
  }
}

/** Injection points, all optional; production passes `getAuthorization` only. */
export type WasmSignalsDeps = {
  /** Complete `Authorization` header value for the next attempt (`Bearer <token>`). */
  getAuthorization?: () => Promise<string | null>;
  loadCore?: () => Promise<SignalsCoreWasm | null>;
  /** The artifact is unavailable; the caller must start the legacy stream. */
  onUnavailable?: () => void;
};

/**
 * Drive the signals stream through the wasm transport core.
 *
 * The handle mirrors `connectSignalsStream`: attempts run in the background and `close()` stops
 * the loop. `onOpen` fires on the first event of an attempt — the server always writes `connected`
 * first (`hub.rs`, `subscribe`), so this is the same point the TS client reports as opened.
 */
export function connectSignalsStreamWasm(
  options: ConnectSignalsStreamOptions,
  deps: WasmSignalsDeps = {},
): SignalsStreamHandle {
  const loadCore = deps.loadCore ?? loadSignalsCore;
  let closed = false;
  let connected = false;
  let core: SignalsCoreWasm | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  /** Consecutive attempts that never reported "opened", for the JS-level backoff. */
  let failures = 0;

  const fallbackDelay = (): number => {
    const delay = Math.min(MAX_FALLBACK_RECONNECT_MS, FALLBACK_RECONNECT_MS * 2 ** failures);
    failures += 1;
    return delay;
  };

  const stop = (): void => {
    connected = false;
    if (timer) clearTimeout(timer);
    timer = null;
  };

  const closeAttempt = (): void => {
    const wasConnected = connected;
    connected = false;
    if (wasConnected) {
      try {
        options.onClose?.();
      } catch {
        // A throwing handler must not break the loop.
      }
    }
  };

  const schedule = (afterMs: number): void => {
    timer = setTimeout(() => {
      timer = null;
      void run();
    }, Math.max(0, afterMs));
  };

  const run = async (): Promise<void> => {
    if (closed) return;
    if (options.enabled && !options.enabled()) return;
    try {
      if (!core) {
        core = await loadCore();
        if (!core) {
          if (!closed) deps.onUnavailable?.();
          return;
        }
      }
      if (closed || (options.enabled && !options.enabled())) return;

      const authorization = deps.getAuthorization ? await deps.getAuthorization() : null;
      if (closed || (options.enabled && !options.enabled())) return;

      core.setBaseUrl(options.streamBaseUrl || undefined);
      core.setAuthorization(authorization ?? undefined);

      let firstEvent = true;
      const raw = await core.runAttempt((eventName, dataJson) => {
        if (closed) return;
        if (firstEvent) {
          firstEvent = false;
          failures = 0;
          connected = true;
          try {
            options.onOpen?.();
          } catch (error) {
            options.onError?.(error);
          }
        }
        dispatchSignalsSseEvent(eventName, dataJson, options);
      });
      closeAttempt();
      if (closed) return;

      const outcome = parseWasmAttemptOutcome(raw);
      if (outcome?.kind === "reconnect") {
        schedule(outcome.afterMs);
        return;
      }
      if (outcome?.kind === "fatal") {
        options.onError?.(new Error(`realtime stream stopped: ${outcome.class}`));
      } else {
        options.onError?.(new Error("realtime stream returned an unrecognised outcome"));
      }
      // The TS client never stops the loop on a permanent class: it reconnects with the same
      // bounded backoff (`scheduleReconnect` in `connectSignalsStream`). Keeping that behaviour
      // means the shell can recover from a rejected token after the next refresh.
      schedule(fallbackDelay());
    } catch (error) {
      closeAttempt();
      if (closed) return;
      options.onError?.(error);
      schedule(fallbackDelay());
    }
  };

  void run();

  return {
    close() {
      closed = true;
      stop();
    },
    get connected() {
      return connected;
    },
  };
}

/** Injection points of the auto-selecting connector. */
export type AutoSignalsDeps = Omit<WasmSignalsDeps, "onUnavailable"> & {
  /** Called once when the wasm artifact is unavailable and the legacy stream takes over. */
  onFallback?: () => void;
};

/**
 * Pick the transport for this build: wasm when the flag is on and the artifact loads, legacy TS
 * otherwise. The fallback starts before the wasm connector has opened anything, so the dashboard
 * never sees a gap.
 */
export function connectSignalsStreamAuto(
  options: ConnectSignalsStreamOptions,
  deps: AutoSignalsDeps = {},
): SignalsStreamHandle {
  if (!isRealtimeWasmEnabled()) return connectSignalsStream(options);

  let closed = false;
  let legacy: SignalsStreamHandle | null = null;
  const wasm = connectSignalsStreamWasm(options, {
    getAuthorization: deps.getAuthorization,
    loadCore: deps.loadCore,
    onUnavailable: () => {
      if (closed) return;
      legacy = connectSignalsStream(options);
      deps.onFallback?.();
    },
  });

  return {
    close() {
      closed = true;
      wasm.close();
      legacy?.close();
    },
    get connected() {
      return legacy ? legacy.connected : wasm.connected;
    },
  };
}
