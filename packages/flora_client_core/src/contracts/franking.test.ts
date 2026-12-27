import { describe, expect, it } from "vitest";
import {
  FRANKING_MAX_AUDIT_EVENTS,
  FRANKING_MAX_CURSOR_CHARS,
  FRANKING_MAX_DISCLOSURE_BASE64URL_CHARS,
  FRANKING_MAX_OWN_ITEM_ROWS,
  FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS,
  FRANKING_MAX_QUEUE_ITEMS,
  FRANKING_MAX_RECEIPT_SIGNATURE_BASE64URL_CHARS,
  FRANKING_MAX_SERVER_KEY_ID_CHARS,
  FRANKING_MAX_TIMESTAMP_CHARS,
  FRANKING_MAX_USERNAME_CHARS,
  FRANKING_MAX_UUID_CHARS,
  FRANKING_MAX_WRAP_BASE64URL_CHARS,
  FRANKING_MAX_WRAP_ROWS,
  FRANKING_MAX_WRAP_TARGET_ROWS,
  parseFrankingAudit,
  parseFrankingDisclosure,
  parseFrankingQueue,
  parseFrankingServerKey,
  parseFrankingWrapTargets,
  parseMessageFrankingFields,
  parseServerFrankReceipt,
  type FrankingReportMetaDto,
} from "./franking.js";

const REPORT_A: FrankingReportMetaDto = {
  reportUuid: "11111111-1111-1111-1111-111111111111",
  persistedMessageUuid: "22222222-2222-2222-2222-222222222222",
  conversationUuid: "33333333-3333-3333-3333-333333333333",
  category: "abuse",
  status: "open",
  claimedBy: null,
  claimedAt: null,
  createdAt: "2026-08-17T12:00:00.000Z",
  viewerAccountCount: 2,
  hasDisclosure: true,
  verificationStatus: "verifiable",
  reporterUsername: "alice",
  accusedUsername: "bob",
};

const REPORT_B: FrankingReportMetaDto = {
  reportUuid: "44444444-4444-4444-4444-444444444444",
  persistedMessageUuid: "55555555-5555-5555-5555-555555555555",
  conversationUuid: "66666666-6666-6666-6666-666666666666",
  category: "spam",
  status: "claimedAwaitingDisclosure",
  claimedBy: "77777777-7777-7777-7777-777777777777",
  claimedAt: "2026-08-17T13:00:00.000Z",
  createdAt: "2026-08-17T11:00:00.000Z",
  viewerAccountCount: 3,
  hasDisclosure: false,
  verificationStatus: "unverifiable",
  reporterUsername: null,
  accusedUsername: null,
};

describe("parseFrankingQueue", () => {
  it("parses a full queue page with pagination", () => {
    const page = parseFrankingQueue({
      items: [REPORT_A, REPORT_B],
      nextCursor: "opaque-cursor-1",
      hasMore: true,
    });
    expect(page.items).toHaveLength(2);
    expect(page.nextCursor).toBe("opaque-cursor-1");
    expect(page.hasMore).toBe(true);
    expect(page.items[0]?.reportUuid).toBe(REPORT_A.reportUuid);
    expect(page.items[1]?.status).toBe("claimedAwaitingDisclosure");
  });

  it("parses reporter and accused usernames and treats missing as null", () => {
    const withoutNames = {
      reportUuid: REPORT_A.reportUuid,
      persistedMessageUuid: REPORT_A.persistedMessageUuid,
      conversationUuid: REPORT_A.conversationUuid,
      category: REPORT_A.category,
      status: REPORT_A.status,
      claimedBy: REPORT_A.claimedBy,
      claimedAt: REPORT_A.claimedAt,
      createdAt: REPORT_A.createdAt,
      viewerAccountCount: REPORT_A.viewerAccountCount,
      hasDisclosure: REPORT_A.hasDisclosure,
      verificationStatus: REPORT_A.verificationStatus,
    };
    const page = parseFrankingQueue({
      items: [REPORT_A, withoutNames],
      nextCursor: null,
      hasMore: false,
    });
    expect(page.items[0]?.reporterUsername).toBe("alice");
    expect(page.items[0]?.accusedUsername).toBe("bob");
    expect(page.items[1]?.reporterUsername).toBeNull();
    expect(page.items[1]?.accusedUsername).toBeNull();
  });

  it("handles explicit null for claimedBy, claimedAt, and nextCursor", () => {
    const page = parseFrankingQueue({
      items: [{ ...REPORT_A, claimedBy: null, claimedAt: null }],
      nextCursor: null,
      hasMore: false,
    });
    expect(page.items[0]?.claimedBy).toBeNull();
    expect(page.items[0]?.claimedAt).toBeNull();
    expect(page.nextCursor).toBeNull();
  });

  it("preserves camelCase status and audit event strings", () => {
    const page = parseFrankingQueue({
      items: [{ ...REPORT_B, status: "claimedAwaitingDisclosure" }],
      nextCursor: null,
      hasMore: false,
    });
    expect(page.items[0]?.status).toBe("claimedAwaitingDisclosure");

    const audit = parseFrankingAudit({
      viewerAccountCount: 1,
      events: [
        {
          auditUuid: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
          event: "wrapCreated",
          actorUserUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
          subjectUserUuid: null,
          createdAt: "2026-08-17T14:00:00.000Z",
        },
      ],
    });
    expect(audit.events[0]?.event).toBe("wrapCreated");
  });

  it("drops items with unknown status or missing reportUuid", () => {
    const page = parseFrankingQueue({
      items: [
        REPORT_A,
        { ...REPORT_B, status: "claimed_awaiting_disclosure" },
        { ...REPORT_A, reportUuid: "" },
        { ...REPORT_A, reportUuid: undefined },
      ],
      nextCursor: null,
      hasMore: false,
    });
    expect(page.items).toHaveLength(1);
    expect(page.items[0]?.reportUuid).toBe(REPORT_A.reportUuid);
  });

  it("returns empty page for non-object payload", () => {
    expect(parseFrankingQueue(null)).toEqual({
      items: [],
      nextCursor: null,
      hasMore: false,
    });
    expect(parseFrankingQueue("bad")).toEqual({
      items: [],
      nextCursor: null,
      hasMore: false,
    });
  });
});

describe("parseFrankingAudit", () => {
  it("parses viewerAccountCount and events array", () => {
    const audit = parseFrankingAudit({
      viewerAccountCount: 4,
      events: [
        {
          auditUuid: "cccccccc-cccc-cccc-cccc-cccccccccccc",
          event: "claimed",
          actorUserUuid: "dddddddd-dddd-dddd-dddd-dddddddddddd",
          subjectUserUuid: "eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee",
          createdAt: "2026-08-17T15:00:00.000Z",
        },
        {
          auditUuid: "ffffffff-ffff-ffff-ffff-ffffffffffff",
          event: "released",
          actorUserUuid: "dddddddd-dddd-dddd-dddd-dddddddddddd",
          subjectUserUuid: null,
          createdAt: "2026-08-17T16:00:00.000Z",
        },
      ],
    });
    expect(audit.viewerAccountCount).toBe(4);
    expect(audit.events).toHaveLength(2);
    expect(audit.events[0]?.subjectUserUuid).toBe("eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee");
    expect(audit.events[1]?.subjectUserUuid).toBeNull();
  });
});

describe("parseServerFrankReceipt", () => {
  it("reads camelCase receipt or returns null", () => {
    expect(
      parseServerFrankReceipt({
        signatureBase64Url: "sig",
        serverFrankingKeyId: "kid",
        serverReceivedAt: "2026-01-01T00:00:00.000Z",
      }),
    ).toEqual({
      signatureBase64Url: "sig",
      serverFrankingKeyId: "kid",
      serverReceivedAt: "2026-01-01T00:00:00.000Z",
    });
    expect(parseServerFrankReceipt(null)).toBeNull();
    expect(parseServerFrankReceipt({ signatureBase64Url: "sig" })).toBeNull();
  });
});

describe("parseFrankingWrapTargets", () => {
  it("keeps complete device rows", () => {
    const page = parseFrankingWrapTargets({
      items: [
        {
          userUuid: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
          deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
          agreementPublicKeyBase64Url: "pk",
        },
        { userUuid: "skip" },
      ],
    });
    expect(page.items).toEqual([
      {
        userUuid: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
        deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
        agreementPublicKeyBase64Url: "pk",
      },
    ]);
    expect(page.ownItems).toEqual([]);
  });

  it("parses ownItems for reporter backup wraps", () => {
    const page = parseFrankingWrapTargets({
      items: [],
      ownItems: [
        {
          userUuid: "cccccccc-cccc-cccc-cccc-cccccccccccc",
          deviceUuid: "dddddddd-dddd-dddd-dddd-dddddddddddd",
          agreementPublicKeyBase64Url: "own",
        },
      ],
    });
    expect(page.ownItems).toHaveLength(1);
    expect(page.ownItems[0]?.agreementPublicKeyBase64Url).toBe("own");
  });
});

describe("parseFrankingServerKey", () => {
  it("reads nested wrapTargets and the top-level roster flag", () => {
    const page = parseFrankingServerKey({
      serverFrankingKeyId: "kid",
      publicKeyBase64Url: "pk",
      wrapTargets: {
        items: [
          {
            userUuid: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
            deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
            agreementPublicKeyBase64Url: "pk",
          },
        ],
        ownItems: [],
      },
      reviewerRosterReady: false,
    });
    expect(page.serverFrankingKeyId).toBe("kid");
    expect(page.publicKeyBase64Url).toBe("pk");
    expect(page.reviewerRosterReady).toBe(false);
    expect(page.wrapTargets.items).toHaveLength(1);
    expect(page.wrapTargets).not.toHaveProperty("reviewerRosterReady");
  });
});

describe("parseFrankingDisclosure", () => {
  it("parses ciphertext, own wraps, and optional receipt fields", () => {
    const dto = parseFrankingDisclosure({
      disclosureCiphertext: "sealed",
      wraps: [
        { deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb", wrappedKey: "wk" },
        { deviceUuid: "skip-me" },
      ],
      serverFrankReceipt: {
        signatureBase64Url: "sig",
        serverFrankingKeyId: "kid",
        serverReceivedAt: "2026-01-01T00:00:00.000Z",
      },
      frankTagBase64Url: "tag",
      verificationStatus: "verifiable",
    });
    expect(dto.disclosureCiphertext).toBe("sealed");
    expect(dto.wraps).toEqual([
      { deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb", wrappedKey: "wk" },
    ]);
    expect(dto.frankTagBase64Url).toBe("tag");
    expect(dto.verificationStatus).toBe("verifiable");
    expect(dto.serverFrankReceipt?.serverFrankingKeyId).toBe("kid");
  });

  it("treats missing receipt and empty frank tag as null", () => {
    const dto = parseFrankingDisclosure({
      disclosureCiphertext: "sealed",
      wraps: [],
      serverFrankReceipt: null,
      frankTagBase64Url: "",
      verificationStatus: "unverifiable",
    });
    expect(dto.serverFrankReceipt).toBeNull();
    expect(dto.frankTagBase64Url).toBeNull();
    expect(dto.verificationStatus).toBe("unverifiable");
  });

  it("throws when ciphertext or verificationStatus is missing", () => {
    expect(() => parseFrankingDisclosure(null)).toThrow(/disclosureCiphertext/);
    expect(() =>
      parseFrankingDisclosure({ wraps: [], verificationStatus: "verifiable" }),
    ).toThrow(/disclosureCiphertext/);
    expect(() => parseFrankingDisclosure({ disclosureCiphertext: "sealed" })).toThrow(
      /verificationStatus/,
    );
  });
});

describe("parseMessageFrankingFields", () => {
  it("reads frank tag and receipt from a message object", () => {
    expect(
      parseMessageFrankingFields({
        frankTagBase64Url: "tag",
        serverFrankReceipt: {
          signatureBase64Url: "sig",
          serverFrankingKeyId: "kid",
          serverReceivedAt: "2026-01-01T00:00:00.000Z",
        },
      }),
    ).toEqual({
      frankTagBase64Url: "tag",
      serverFrankReceipt: {
        signatureBase64Url: "sig",
        serverFrankingKeyId: "kid",
        serverReceivedAt: "2026-01-01T00:00:00.000Z",
      },
    });
    expect(parseMessageFrankingFields({}).frankTagBase64Url).toBeNull();
    expect(parseMessageFrankingFields({}).serverFrankReceipt).toBeNull();
  });
});

describe("franking contract caps", () => {
  const validWrapTarget = {
    userUuid: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
    deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
    agreementPublicKeyBase64Url: "pk",
  };

  it("drops wrapTarget rows with oversized strings and caps the row count", () => {
    const page = parseFrankingWrapTargets({
      items: [
        { ...validWrapTarget, userUuid: "a".repeat(FRANKING_MAX_UUID_CHARS + 1) },
        { ...validWrapTarget, deviceUuid: "d".repeat(FRANKING_MAX_UUID_CHARS + 1) },
        {
          ...validWrapTarget,
          agreementPublicKeyBase64Url: "k".repeat(
            FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS + 1,
          ),
        },
        validWrapTarget,
      ],
      ownItems: Array.from({ length: FRANKING_MAX_OWN_ITEM_ROWS + 5 }, () => validWrapTarget),
    });
    expect(page.items).toEqual([validWrapTarget]);
    expect(page.ownItems).toHaveLength(FRANKING_MAX_OWN_ITEM_ROWS);

    const items = Array.from(
      { length: FRANKING_MAX_WRAP_TARGET_ROWS + 5 },
      () => validWrapTarget,
    );
    expect(parseFrankingWrapTargets({ items, ownItems: [] }).items).toHaveLength(
      FRANKING_MAX_WRAP_TARGET_ROWS,
    );
  });

  it("treats an oversized server public key as unavailable", () => {
    const oversized = parseFrankingServerKey({
      serverFrankingKeyId: "kid",
      publicKeyBase64Url: "A".repeat(FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS + 1),
      wrapTargets: { items: [], ownItems: [] },
      reviewerRosterReady: true,
    });
    expect(oversized.publicKeyBase64Url).toBeNull();
    expect(
      parseFrankingServerKey({
        serverFrankingKeyId: "k".repeat(FRANKING_MAX_SERVER_KEY_ID_CHARS + 1),
      }).serverFrankingKeyId,
    ).toBeNull();
    expect(
      parseFrankingServerKey({ publicKeyBase64Url: "A".repeat(43) }).publicKeyBase64Url,
    ).toHaveLength(43);
  });

  it("rejects an oversized disclosureCiphertext or wraps list", () => {
    expect(() =>
      parseFrankingDisclosure({
        disclosureCiphertext: "A".repeat(FRANKING_MAX_DISCLOSURE_BASE64URL_CHARS + 1),
        wraps: [],
        verificationStatus: "verifiable",
      }),
    ).toThrow(/disclosureCiphertext.*превышает лимит/);

    const wraps = Array.from({ length: FRANKING_MAX_WRAP_ROWS + 1 }, () => ({
      deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
      wrappedKey: "wk",
    }));
    expect(() =>
      parseFrankingDisclosure({
        disclosureCiphertext: "sealed",
        wraps,
        verificationStatus: "verifiable",
      }),
    ).toThrow(/wraps.*превышает лимит/);
  });

  it("drops disclosure wraps with oversized strings and keeps the boundary sizes", () => {
    const dto = parseFrankingDisclosure({
      disclosureCiphertext: "A".repeat(FRANKING_MAX_DISCLOSURE_BASE64URL_CHARS),
      wraps: [
        { deviceUuid: "d".repeat(FRANKING_MAX_UUID_CHARS + 1), wrappedKey: "wk" },
        {
          deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
          wrappedKey: "A".repeat(FRANKING_MAX_WRAP_BASE64URL_CHARS + 1),
        },
        {
          deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
          wrappedKey: "A".repeat(FRANKING_MAX_WRAP_BASE64URL_CHARS),
        },
      ],
      verificationStatus: "verifiable",
    });
    expect(dto.wraps).toHaveLength(1);
    expect(dto.wraps[0]?.wrappedKey).toHaveLength(FRANKING_MAX_WRAP_BASE64URL_CHARS);

    const wraps = Array.from({ length: FRANKING_MAX_WRAP_ROWS }, () => ({
      deviceUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
      wrappedKey: "wk",
    }));
    expect(
      parseFrankingDisclosure({
        disclosureCiphertext: "sealed",
        wraps,
        verificationStatus: "verifiable",
      }).wraps,
    ).toHaveLength(FRANKING_MAX_WRAP_ROWS);
  });

  it("drops oversized receipt, key id, timestamp and frank tag strings", () => {
    expect(
      parseServerFrankReceipt({
        signatureBase64Url: "A".repeat(FRANKING_MAX_RECEIPT_SIGNATURE_BASE64URL_CHARS + 1),
        serverFrankingKeyId: "kid",
        serverReceivedAt: "2026-01-01T00:00:00.000Z",
      }),
    ).toBeNull();
    expect(
      parseServerFrankReceipt({
        signatureBase64Url: "sig",
        serverFrankingKeyId: "k".repeat(FRANKING_MAX_SERVER_KEY_ID_CHARS + 1),
        serverReceivedAt: "2026-01-01T00:00:00.000Z",
      }),
    ).toBeNull();
    expect(
      parseServerFrankReceipt({
        signatureBase64Url: "sig",
        serverFrankingKeyId: "kid",
        serverReceivedAt: "t".repeat(FRANKING_MAX_TIMESTAMP_CHARS + 1),
      }),
    ).toBeNull();
    expect(
      parseMessageFrankingFields({ frankTagBase64Url: "t".repeat(44) }).frankTagBase64Url,
    ).toBeNull();
    expect(
      parseMessageFrankingFields({ frankTagBase64Url: "t".repeat(43) }).frankTagBase64Url,
    ).toHaveLength(43);
  });

  it("caps queue items and cursor and drops oversized report meta strings", () => {
    expect(FRANKING_MAX_QUEUE_ITEMS).toBe(200);
    expect(FRANKING_MAX_CURSOR_CHARS).toBe(256);
    expect(FRANKING_MAX_USERNAME_CHARS).toBe(128);

    const items = Array.from({ length: FRANKING_MAX_QUEUE_ITEMS + 5 }, () => REPORT_A);
    const page = parseFrankingQueue({
      items,
      nextCursor: "c".repeat(FRANKING_MAX_CURSOR_CHARS),
      hasMore: true,
    });
    expect(page.items).toHaveLength(FRANKING_MAX_QUEUE_ITEMS);
    expect(page.nextCursor).toHaveLength(FRANKING_MAX_CURSOR_CHARS);
    expect(
      parseFrankingQueue({
        items: [],
        nextCursor: "c".repeat(FRANKING_MAX_CURSOR_CHARS + 1),
        hasMore: false,
      }).nextCursor,
    ).toBeNull();
    expect(parseFrankingQueue({ items: [], nextCursor: "", hasMore: false }).nextCursor).toBeNull();

    const filtered = parseFrankingQueue({
      items: [
        { ...REPORT_A, reportUuid: "r".repeat(FRANKING_MAX_UUID_CHARS + 1) },
        { ...REPORT_A, persistedMessageUuid: "p".repeat(FRANKING_MAX_UUID_CHARS + 1) },
        { ...REPORT_A, conversationUuid: "c".repeat(FRANKING_MAX_UUID_CHARS + 1) },
        { ...REPORT_A, createdAt: "t".repeat(FRANKING_MAX_TIMESTAMP_CHARS + 1) },
        {
          ...REPORT_A,
          claimedBy: "u".repeat(FRANKING_MAX_UUID_CHARS + 1),
          claimedAt: "t".repeat(FRANKING_MAX_TIMESTAMP_CHARS + 1),
          reporterUsername: "n".repeat(FRANKING_MAX_USERNAME_CHARS + 1),
          accusedUsername: "m".repeat(FRANKING_MAX_USERNAME_CHARS + 1),
        },
      ],
      nextCursor: null,
      hasMore: false,
    });
    expect(filtered.items).toHaveLength(1);
    expect(filtered.items[0]?.claimedBy).toBeNull();
    expect(filtered.items[0]?.claimedAt).toBeNull();
    expect(filtered.items[0]?.reporterUsername).toBeNull();
    expect(filtered.items[0]?.accusedUsername).toBeNull();

    const boundary = parseFrankingQueue({
      items: [
        {
          ...REPORT_A,
          reportUuid: "r".repeat(FRANKING_MAX_UUID_CHARS),
          persistedMessageUuid: "p".repeat(FRANKING_MAX_UUID_CHARS),
          conversationUuid: "c".repeat(FRANKING_MAX_UUID_CHARS),
          createdAt: "t".repeat(FRANKING_MAX_TIMESTAMP_CHARS),
          claimedBy: "u".repeat(FRANKING_MAX_UUID_CHARS),
          claimedAt: "a".repeat(FRANKING_MAX_TIMESTAMP_CHARS),
          reporterUsername: "n".repeat(FRANKING_MAX_USERNAME_CHARS),
          accusedUsername: "m".repeat(FRANKING_MAX_USERNAME_CHARS),
        },
      ],
      nextCursor: null,
      hasMore: false,
    });
    expect(boundary.items).toHaveLength(1);
    expect(boundary.items[0]?.reportUuid).toHaveLength(FRANKING_MAX_UUID_CHARS);
    expect(boundary.items[0]?.persistedMessageUuid).toHaveLength(FRANKING_MAX_UUID_CHARS);
    expect(boundary.items[0]?.conversationUuid).toHaveLength(FRANKING_MAX_UUID_CHARS);
    expect(boundary.items[0]?.createdAt).toHaveLength(FRANKING_MAX_TIMESTAMP_CHARS);
    expect(boundary.items[0]?.claimedBy).toHaveLength(FRANKING_MAX_UUID_CHARS);
    expect(boundary.items[0]?.claimedAt).toHaveLength(FRANKING_MAX_TIMESTAMP_CHARS);
    expect(boundary.items[0]?.reporterUsername).toHaveLength(FRANKING_MAX_USERNAME_CHARS);
    expect(boundary.items[0]?.accusedUsername).toHaveLength(FRANKING_MAX_USERNAME_CHARS);
  });

  it("caps audit events and drops oversized audit strings", () => {
    expect(FRANKING_MAX_AUDIT_EVENTS).toBe(512);
    const validEvent = {
      auditUuid: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
      event: "wrapCreated",
      actorUserUuid: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
      subjectUserUuid: null,
      createdAt: "2026-08-17T14:00:00.000Z",
    };

    const events = Array.from({ length: FRANKING_MAX_AUDIT_EVENTS + 5 }, () => validEvent);
    expect(parseFrankingAudit({ viewerAccountCount: 1, events }).events).toHaveLength(
      FRANKING_MAX_AUDIT_EVENTS,
    );

    const filtered = parseFrankingAudit({
      viewerAccountCount: 1,
      events: [
        { ...validEvent, auditUuid: "a".repeat(FRANKING_MAX_UUID_CHARS + 1) },
        { ...validEvent, actorUserUuid: "a".repeat(FRANKING_MAX_UUID_CHARS + 1) },
        { ...validEvent, createdAt: "t".repeat(FRANKING_MAX_TIMESTAMP_CHARS + 1) },
        { ...validEvent, subjectUserUuid: "s".repeat(FRANKING_MAX_UUID_CHARS + 1) },
      ],
    });
    expect(filtered.events).toHaveLength(1);
    expect(filtered.events[0]?.subjectUserUuid).toBeNull();

    const boundary = parseFrankingAudit({
      viewerAccountCount: 1,
      events: [
        {
          ...validEvent,
          auditUuid: "a".repeat(FRANKING_MAX_UUID_CHARS),
          actorUserUuid: "b".repeat(FRANKING_MAX_UUID_CHARS),
          subjectUserUuid: "s".repeat(FRANKING_MAX_UUID_CHARS),
          createdAt: "t".repeat(FRANKING_MAX_TIMESTAMP_CHARS),
        },
      ],
    });
    expect(boundary.events).toHaveLength(1);
    expect(boundary.events[0]?.auditUuid).toHaveLength(FRANKING_MAX_UUID_CHARS);
    expect(boundary.events[0]?.actorUserUuid).toHaveLength(FRANKING_MAX_UUID_CHARS);
    expect(boundary.events[0]?.subjectUserUuid).toHaveLength(FRANKING_MAX_UUID_CHARS);
    expect(boundary.events[0]?.createdAt).toHaveLength(FRANKING_MAX_TIMESTAMP_CHARS);
  });
});
