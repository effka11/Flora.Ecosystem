import { afterEach, beforeEach, describe, expect, it } from "vitest";

import type { FscpV2Host, FscpV2HostReceiveResult } from "../../modules/flora_client_ffi/src/v2_host";
import { clearV2OwnPlaintexts, recordV2OwnPlaintext } from "./v2_own_plaintext";
import { createV2Preview, type V2PreviewDeps } from "./v2_preview";

const OWNER = "11111111-1111-4111-8111-111111111111";
const SENDER = "22222222-2222-4222-8222-222222222222";
const SENDER_DEVICE = "33333333-3333-4333-8333-333333333333";
const CREATED_AT = "2026-12-09T10:00:00.000Z";

const V1_WIRE = "fscp1:AAECAwQFBgc";
const BROKEN_V2_WIRE = "fscp2:!!not-base64!!";
const NO_SENDER_IDS_WIRE = v2Wire({ version: 2 });

type PreviewHost = Pick<FscpV2Host, "receiveDmPreview">;

type RecordingHost = Readonly<{
  host: PreviewHost;
  requests: unknown[];
  /** Calls that reached the persisting `receiveDm`; a list preview must never produce one. */
  persistedCalls: () => number;
}>;

/** A host whose one verdict answers every preview call; both receive methods are recorded. */
function recordingHost(result: FscpV2HostReceiveResult): RecordingHost {
  const requests: unknown[] = [];
  const persisted = { count: 0 };
  const host: PreviewHost & Pick<FscpV2Host, "receiveDm"> = {
    receiveDm: () => {
      persisted.count += 1;
      return Promise.resolve(result);
    },
    receiveDmPreview: (request) => {
      requests.push(request);
      return Promise.resolve(result);
    },
  };
  return { host, requests, persistedCalls: () => persisted.count };
}

type Adapter = Readonly<{
  preview: (wire: string) => Promise<string | null>;
  hostFactoryCalls: () => number;
}>;

/** Build the seam with a counted host factory; a missing `host` option resolves to `null`. */
function adapterOf(options: { host?: PreviewHost | null } = {}): Adapter {
  const hostFactoryCalls = { count: 0 };
  const deps: V2PreviewDeps = {
    ownerUserUuid: OWNER,
    host: () => {
      hostFactoryCalls.count += 1;
      return options.host ?? null;
    },
  };
  return {
    preview: createV2Preview(deps),
    hostFactoryCalls: () => hostFactoryCalls.count,
  };
}

function v2Wire(envelope: Record<string, unknown>): string {
  const json = JSON.stringify(envelope);
  return (
    "fscp2:" +
    btoa(json).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "")
  );
}

const WIRE = v2Wire({
  version: 2,
  senderUserUuid: SENDER,
  senderDeviceUuid: SENDER_DEVICE,
});

const DROPPED_RESULT: FscpV2HostReceiveResult = {
  outcome: "dropped",
  plaintext: null,
  rejection: null,
  senderIdentity: null,
  identityVerdict: null,
};

const REJECTED_RESULT: FscpV2HostReceiveResult = {
  outcome: "rejected",
  plaintext: null,
  rejection: "key_mismatch_suspect: secret",
  senderIdentity: null,
  identityVerdict: null,
};

describe("createV2Preview", () => {
  it("returns the first non-blank text block for an opened verdict", async () => {
    const { host, requests } = recordingHost({
      outcome: "opened",
      plaintext: {
        type: "blocks",
        version: 2,
        blocks: [
          { kind: "text", body: "   " },
          { kind: "text", body: `  привет \n` },
        ],
        clientCreatedAt: CREATED_AT,
      },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBe("привет");
    expect(requests).toHaveLength(1);
  });

  it("returns the text for a stored verdict", async () => {
    const { host } = recordingHost({
      outcome: "stored",
      plaintext: {
        type: "blocks",
        version: 2,
        blocks: [{ kind: "text", body: "stored text" }],
        clientCreatedAt: CREATED_AT,
      },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBe("stored text");
  });

  it("resolves a non-v2 wire to null without touching the host", async () => {
    const { host, requests } = recordingHost({
      outcome: "opened",
      plaintext: { type: "text", body: "ignored" },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview, hostFactoryCalls } = adapterOf({ host });

    await expect(preview(V1_WIRE)).resolves.toBeNull();
    await expect(preview("  hello  ")).resolves.toBeNull();

    expect(hostFactoryCalls()).toBe(0);
    expect(requests).toHaveLength(0);
  });

  it("resolves an fscp2 wire with unreadable sender facts to null without touching the host", async () => {
    const { host, requests } = recordingHost({
      outcome: "opened",
      plaintext: { type: "text", body: "ignored" },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview, hostFactoryCalls } = adapterOf({ host });

    await expect(preview(BROKEN_V2_WIRE)).resolves.toBeNull();
    await expect(preview(NO_SENDER_IDS_WIRE)).resolves.toBeNull();

    expect(hostFactoryCalls()).toBe(0);
    expect(requests).toHaveLength(0);
  });

  it("resolves to null when the host is not available", async () => {
    const { preview } = adapterOf({ host: null });

    await expect(preview(WIRE)).resolves.toBeNull();
  });

  it("opens through receiveDmPreview and never the persisting receiveDm", async () => {
    const { host, requests, persistedCalls } = recordingHost({
      outcome: "opened",
      plaintext: {
        type: "blocks",
        version: 2,
        blocks: [{ kind: "text", body: "preview text" }],
        clientCreatedAt: CREATED_AT,
      },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBe("preview text");
    expect(requests).toHaveLength(1);
    expect(persistedCalls()).toBe(0);
  });

  it("resolves dropped and rejected verdicts to null", async () => {
    const dropped = adapterOf({ host: recordingHost(DROPPED_RESULT).host });
    const rejected = adapterOf({ host: recordingHost(REJECTED_RESULT).host });

    await expect(dropped.preview(WIRE)).resolves.toBeNull();
    await expect(rejected.preview(WIRE)).resolves.toBeNull();
  });

  it("resolves a malformed plaintext to null instead of throwing", async () => {
    const { host } = recordingHost({
      outcome: "opened",
      plaintext: {},
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBeNull();
  });

  it("resolves a plaintext without a non-blank text block to null", async () => {
    const { host } = recordingHost({
      outcome: "opened",
      plaintext: {
        type: "blocks",
        version: 2,
        blocks: [
          { kind: "text", body: "   " },
          {
            kind: "image",
            assetUuid: "asset-1",
            contentType: "image/png",
            encryption: {
              algorithm: "aes-gcm",
              keyBase64Url: "key",
              nonceBase64Url: "nonce",
            },
          },
        ],
        clientCreatedAt: CREATED_AT,
      },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBeNull();
  });

  it("collapses a throwing receiveDmPreview to null instead of throwing", async () => {
    const failure = new Error("host exploded");
    const rejecting: PreviewHost = {
      receiveDmPreview: () => Promise.reject(failure),
    };
    const throwing: PreviewHost = {
      receiveDmPreview: () => {
        throw failure;
      },
    };

    await expect(adapterOf({ host: rejecting }).preview(WIRE)).resolves.toBeNull();
    await expect(adapterOf({ host: throwing }).preview(WIRE)).resolves.toBeNull();
  });

  it("resolves an empty or whitespace-only wire to null", async () => {
    const { host } = recordingHost({
      outcome: "opened",
      plaintext: { type: "text", body: "ignored" },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
    const { preview, hostFactoryCalls } = adapterOf({ host });

    await expect(preview("")).resolves.toBeNull();
    await expect(preview("   \t\n")).resolves.toBeNull();

    expect(hostFactoryCalls()).toBe(0);
  });
});

describe("createV2Preview with the own-send cache", () => {
  const OTHER_OWNER = "44444444-4444-4444-8444-444444444444";
  const OWN_TEXT = "own cached preview";
  const HOST_TEXT = "host opened preview";

  beforeEach(() => {
    clearV2OwnPlaintexts();
  });

  afterEach(() => {
    clearV2OwnPlaintexts();
  });

  /** A host that opens every call to one text block; its requests are recorded. */
  function openedHost(text: string): RecordingHost {
    return recordingHost({
      outcome: "opened",
      plaintext: {
        type: "blocks",
        version: 2,
        blocks: [{ kind: "text", body: text }],
        clientCreatedAt: CREATED_AT,
      },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
  }

  it("answers an own cached wire from the cache without a host call", async () => {
    recordV2OwnPlaintext(OWNER, {
      messageUuid: "row-1",
      wire: WIRE,
      text: OWN_TEXT,
      createdAt: CREATED_AT,
    });
    const { host, requests, persistedCalls } = openedHost(HOST_TEXT);
    const { preview, hostFactoryCalls } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBe(OWN_TEXT);
    await expect(preview(`  ${WIRE}  `)).resolves.toBe(OWN_TEXT);

    expect(hostFactoryCalls()).toBe(0);
    expect(requests).toHaveLength(0);
    expect(persistedCalls()).toBe(0);
  });

  it("opens the receive path when the own cache has no record", async () => {
    const { host, requests } = openedHost(HOST_TEXT);
    const { preview } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBe(HOST_TEXT);
    expect(requests).toHaveLength(1);
  });

  it("does not answer a record cached for another owner", async () => {
    recordV2OwnPlaintext(OTHER_OWNER, {
      messageUuid: "row-1",
      wire: WIRE,
      text: OWN_TEXT,
      createdAt: CREATED_AT,
    });
    const { host, requests } = openedHost(HOST_TEXT);
    const { preview } = adapterOf({ host });

    await expect(preview(WIRE)).resolves.toBe(HOST_TEXT);
    expect(requests).toHaveLength(1);
  });
});
