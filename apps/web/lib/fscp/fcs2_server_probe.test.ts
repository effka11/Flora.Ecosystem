import assert from "node:assert/strict";
import test from "node:test";
import type { E2eV2Fetch } from "../messaging_e2e_v2_api.js";
import { isFcs2Server } from "./fcs2_server_probe.js";

const OWNER = "11111111-1111-4111-8111-111111111111";

function recordingFetch(respond: () => Response): { fetchImpl: E2eV2Fetch; calls: string[] } {
  const calls: string[] = [];
  const fetchImpl: E2eV2Fetch = (urlOrPath) => {
    calls.push(urlOrPath);
    return Promise.resolve(respond());
  };
  return { fetchImpl, calls };
}

test("isFcs2Server answers true when the fcs2 device route responds", async () => {
  const { fetchImpl, calls } = recordingFetch(() =>
    Response.json({ primaryKeyEpochId: null, devices: [] }),
  );

  assert.equal(await isFcs2Server(` ${OWNER} `, fetchImpl), true);
  assert.deepEqual(calls, [`/api/messaging/e2e/users/${OWNER}/devices`]);
});

test("isFcs2Server answers false on a legacy server that does not mount the route", async () => {
  for (const status of [404, 405]) {
    const { fetchImpl } = recordingFetch(() =>
      Response.json({ error: "not found" }, { status }),
    );
    assert.equal(await isFcs2Server(OWNER, fetchImpl), false, `status ${status}`);
  }
});

test("isFcs2Server treats a blank owner as not fcs2 without a request", async () => {
  const { fetchImpl, calls } = recordingFetch(() => Response.json({}));
  assert.equal(await isFcs2Server("  ", fetchImpl), false);
  assert.deepEqual(calls, []);
});

test("isFcs2Server propagates non-route failures so the caller can fail open", async () => {
  const { fetchImpl } = recordingFetch(() => Response.json({ error: "boom" }, { status: 500 }));
  await assert.rejects(isFcs2Server(OWNER, fetchImpl), /boom/);
});
