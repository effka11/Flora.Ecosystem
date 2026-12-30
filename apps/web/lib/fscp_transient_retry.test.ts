import assert from "node:assert/strict";
import test from "node:test";
import {
  FSCP_TRANSIENT_RETRY_DELAYS_MS,
  fscpTransientRetryDelayMs,
} from "./fscp_transient_retry";

test("transient retry delays grow and keep retrying at the capped cadence", () => {
  assert.deepEqual([...FSCP_TRANSIENT_RETRY_DELAYS_MS], [
    2_000, 5_000, 10_000, 20_000, 30_000,
  ]);
  assert.equal(fscpTransientRetryDelayMs(1), 2_000);
  assert.equal(fscpTransientRetryDelayMs(2), 5_000);
  assert.equal(fscpTransientRetryDelayMs(5), 30_000);
  assert.equal(fscpTransientRetryDelayMs(6), 30_000);
  assert.equal(fscpTransientRetryDelayMs(100), 30_000);
});

test("retry attempts below one clamp to the first delay", () => {
  assert.equal(fscpTransientRetryDelayMs(0), 2_000);
  assert.equal(fscpTransientRetryDelayMs(-3), 2_000);
  assert.equal(fscpTransientRetryDelayMs(1.9), 2_000);
});
