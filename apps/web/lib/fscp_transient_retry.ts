/**
 * Retry cadence for passwordless recovery from a transient FSCP resolve failure.
 *
 * The chat banner promises automatic retries while transient network errors persist. The last
 * delay repeats so the loop never stops with a stale banner waiting for a manual reload.
 */

/** Delays after consecutive failures; the final delay repeats for every later attempt. */
export const FSCP_TRANSIENT_RETRY_DELAYS_MS = Object.freeze([
  2_000, 5_000, 10_000, 20_000, 30_000,
]);

/** Delay before retry `attempt` (1-based); attempts beyond the ladder reuse the last delay. */
export function fscpTransientRetryDelayMs(attempt: number): number {
  const delays = FSCP_TRANSIENT_RETRY_DELAYS_MS;
  const index = Math.min(Math.max(Math.trunc(attempt), 1) - 1, delays.length - 1);
  return delays[index] ?? delays[delays.length - 1] ?? 30_000;
}
