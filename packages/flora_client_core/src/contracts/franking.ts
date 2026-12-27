import { asRecord, readBool, readNum, readStr, type ParseContext } from "./parse.js";

export type FrankingReportCategory = "abuse" | "threats" | "spam" | "csam" | "other";

export const FRANKING_REPORT_CATEGORIES: readonly FrankingReportCategory[] = [
  "abuse",
  "threats",
  "spam",
  "csam",
  "other",
];

/** Server cap on `disclosureCiphertext` (262144 decoded bytes) in unpadded base64url. */
export const FRANKING_MAX_DISCLOSURE_BASE64URL_CHARS = 349526;
/** Server cap on `wrappedKey` (8192 decoded bytes) in unpadded base64url. */
export const FRANKING_MAX_WRAP_BASE64URL_CHARS = 10923;
/** Cap on `wraps[]` rows of one disclosure. */
export const FRANKING_MAX_WRAP_ROWS = 256;
/** Cap on `wrapTargets.ownItems` rows of one server key. */
export const FRANKING_MAX_OWN_ITEM_ROWS = 256;
/** Cap on `wrapTargets.items` rows of one server key. */
export const FRANKING_MAX_WRAP_TARGET_ROWS = 256;
/** Cap on UUID-shaped franking fields (a UUID is 36 chars; headroom for whitespace/case). */
export const FRANKING_MAX_UUID_CHARS = 64;
/** Cap on base64url public-key fields (32 bytes encode to 43 chars; headroom for trim). */
export const FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS = 64;
/** Cap on a 32-byte frank tag in unpadded base64url. */
export const FRANKING_MAX_FRANK_TAG_BASE64URL_CHARS = 43;
/** Cap on a 64-byte server receipt signature in unpadded base64url. */
export const FRANKING_MAX_RECEIPT_SIGNATURE_BASE64URL_CHARS = 86;
/** Cap on `serverFrankingKeyId` and other short server identifiers. */
export const FRANKING_MAX_SERVER_KEY_ID_CHARS = 128;
/** Cap on an RFC3339 timestamp string. */
export const FRANKING_MAX_TIMESTAMP_CHARS = 64;
/** Cap on `blocks` returned by the reviewer review (protocol plaintext blocks). */
export const FRANKING_REVIEW_MAX_BLOCKS = 256;
/** Cap on `items[]` of one report queue page (the server page size is 200). */
export const FRANKING_MAX_QUEUE_ITEMS = 200;
/** Cap on `events[]` of one report audit. */
export const FRANKING_MAX_AUDIT_EVENTS = 512;
/** Cap on the opaque queue `nextCursor` (server cursor encodes `"<timestamp>|<uuid>"`). */
export const FRANKING_MAX_CURSOR_CHARS = 256;
/** Cap on a username shown in report meta (the server caps usernames at 50 bytes). */
export const FRANKING_MAX_USERNAME_CHARS = 128;

export type ServerFrankReceiptDto = {
  signatureBase64Url: string;
  serverFrankingKeyId: string;
  serverReceivedAt: string;
};

export function parseServerFrankReceipt(
  raw: unknown,
  ctx?: ParseContext,
): ServerFrankReceiptDto | null {
  const o = asRecord(raw);
  if (!o) return null;
  const fb = ctx?.onPascalFallback;
  const signatureBase64Url = readStr(o, ["signatureBase64Url", "SignatureBase64Url"], fb);
  const serverFrankingKeyId = readStr(o, ["serverFrankingKeyId", "ServerFrankingKeyId"], fb);
  const serverReceivedAt = readStr(o, ["serverReceivedAt", "ServerReceivedAt"], fb);
  if (!signatureBase64Url || !serverFrankingKeyId || !serverReceivedAt) return null;
  if (
    signatureBase64Url.length > FRANKING_MAX_RECEIPT_SIGNATURE_BASE64URL_CHARS ||
    serverFrankingKeyId.length > FRANKING_MAX_SERVER_KEY_ID_CHARS ||
    serverReceivedAt.length > FRANKING_MAX_TIMESTAMP_CHARS
  ) {
    return null;
  }
  return { signatureBase64Url, serverFrankingKeyId, serverReceivedAt };
}

export function parseMessageFrankingFields(
  raw: Record<string, unknown>,
  ctx?: ParseContext,
): {
  serverFrankReceipt: ServerFrankReceiptDto | null;
  frankTagBase64Url: string | null;
} {
  const fb = ctx?.onPascalFallback;
  const frankTagBase64Url = readStr(raw, ["frankTagBase64Url", "FrankTagBase64Url"], fb);
  return {
    serverFrankReceipt: parseServerFrankReceipt(
      raw.serverFrankReceipt ?? raw.ServerFrankReceipt,
      ctx,
    ),
    frankTagBase64Url:
      frankTagBase64Url.length > 0 &&
      frankTagBase64Url.length <= FRANKING_MAX_FRANK_TAG_BASE64URL_CHARS
        ? frankTagBase64Url
        : null,
  };
}

export type FrankingDisclosureWrapDto = {
  userUuid: string;
  deviceUuid: string;
  wrappedKey: string;
};

/** Wrap returned to the viewer on GET disclosure (`FrankingOwnWrapDto` on the wire). */
export type FrankingOwnWrapDto = {
  deviceUuid: string;
  wrappedKey: string;
};

export type FrankingWrapTargetDto = {
  userUuid: string;
  deviceUuid: string;
  agreementPublicKeyBase64Url: string;
};

export type FrankingWrapTargetsDto = {
  items: FrankingWrapTargetDto[];
  ownItems: FrankingWrapTargetDto[];
};

function parseWrapTargetList(
  raw: unknown,
  ctx: ParseContext | undefined,
  maxRows: number,
): FrankingWrapTargetDto[] {
  if (!Array.isArray(raw)) return [];
  const fb = ctx?.onPascalFallback;
  return raw.slice(0, maxRows).flatMap((item) => {
    const row = asRecord(item);
    if (!row) return [];
    const userUuid = readStr(row, ["userUuid", "UserUuid"], fb);
    const deviceUuid = readStr(row, ["deviceUuid", "DeviceUuid"], fb);
    const agreementPublicKeyBase64Url = readStr(
      row,
      ["agreementPublicKeyBase64Url", "AgreementPublicKeyBase64Url"],
      fb,
    );
    return userUuid &&
      deviceUuid &&
      agreementPublicKeyBase64Url &&
      userUuid.length <= FRANKING_MAX_UUID_CHARS &&
      deviceUuid.length <= FRANKING_MAX_UUID_CHARS &&
      agreementPublicKeyBase64Url.length <= FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS
      ? [{ userUuid, deviceUuid, agreementPublicKeyBase64Url }]
      : [];
  });
}

function parseOwnWrapList(
  raw: unknown,
  ctx: ParseContext | undefined,
  maxRows: number,
): FrankingOwnWrapDto[] {
  if (!Array.isArray(raw)) return [];
  const fb = ctx?.onPascalFallback;
  return raw.slice(0, maxRows).flatMap((item) => {
    const row = asRecord(item);
    if (!row) return [];
    const deviceUuid = readStr(row, ["deviceUuid", "DeviceUuid"], fb);
    const wrappedKey = readStr(row, ["wrappedKey", "WrappedKey"], fb);
    return deviceUuid &&
      wrappedKey &&
      deviceUuid.length <= FRANKING_MAX_UUID_CHARS &&
      wrappedKey.length <= FRANKING_MAX_WRAP_BASE64URL_CHARS
      ? [{ deviceUuid, wrappedKey }]
      : [];
  });
}

function rosterReadyFlag(raw: unknown, fallback: boolean): boolean {
  return typeof raw === "boolean" ? raw : fallback;
}

export function parseFrankingWrapTargets(raw: unknown, ctx?: ParseContext): FrankingWrapTargetsDto {
  const o = asRecord(raw);
  if (!o) return { items: [], ownItems: [] };
  return {
    items: parseWrapTargetList(
      o.items ?? o.Items,
      ctx,
      FRANKING_MAX_WRAP_TARGET_ROWS,
    ),
    ownItems: parseWrapTargetList(
      o.ownItems ?? o.OwnItems,
      ctx,
      FRANKING_MAX_OWN_ITEM_ROWS,
    ),
  };
}

export type FrankingServerKeyDto = {
  serverFrankingKeyId: string | null;
  publicKeyBase64Url: string | null;
  wrapTargets: FrankingWrapTargetsDto;
  reviewerRosterReady: boolean;
};

export function parseFrankingServerKey(raw: unknown, ctx?: ParseContext): FrankingServerKeyDto {
  const o = asRecord(raw);
  if (!o) {
    return {
      serverFrankingKeyId: null,
      publicKeyBase64Url: null,
      wrapTargets: { items: [], ownItems: [] },
      reviewerRosterReady: true,
    };
  }
  const fb = ctx?.onPascalFallback;
  const serverFrankingKeyId = readStr(o, ["serverFrankingKeyId", "ServerFrankingKeyId"], fb);
  const publicKeyBase64Url = readStr(o, ["publicKeyBase64Url", "PublicKeyBase64Url"], fb);
  return {
    serverFrankingKeyId:
      serverFrankingKeyId && serverFrankingKeyId.length <= FRANKING_MAX_SERVER_KEY_ID_CHARS
        ? serverFrankingKeyId
        : null,
    publicKeyBase64Url:
      publicKeyBase64Url && publicKeyBase64Url.length <= FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS
        ? publicKeyBase64Url
        : null,
    wrapTargets: parseFrankingWrapTargets(o.wrapTargets ?? o.WrapTargets, ctx),
    reviewerRosterReady: rosterReadyFlag(o.reviewerRosterReady ?? o.ReviewerRosterReady, true),
  };
}

export function parseFrankingDisclosure(raw: unknown, ctx?: ParseContext): FrankingDisclosureDto {
  const o = asRecord(raw);
  if (!o) throw new Error("Некорректный ответ: нет disclosureCiphertext заявки franking.");
  const fb = ctx?.onPascalFallback;
  const disclosureCiphertext = readStr(o, ["disclosureCiphertext", "DisclosureCiphertext"], fb);
  if (!disclosureCiphertext) {
    throw new Error("Некорректный ответ: нет disclosureCiphertext заявки franking.");
  }
  if (disclosureCiphertext.length > FRANKING_MAX_DISCLOSURE_BASE64URL_CHARS) {
    throw new Error(
      "Некорректный ответ: disclosureCiphertext заявки franking превышает лимит.",
    );
  }

  const verificationStatus = parseFrankingVerificationStatus(
    readStr(o, ["verificationStatus", "VerificationStatus"], fb),
  );
  if (!verificationStatus) {
    throw new Error("Некорректный ответ: нет verificationStatus заявки franking.");
  }

  const wrapsRaw = o.wraps ?? o.Wraps;
  if (Array.isArray(wrapsRaw) && wrapsRaw.length > FRANKING_MAX_WRAP_ROWS) {
    throw new Error("Некорректный ответ: wraps заявки franking превышает лимит.");
  }

  const frankTagBase64Url = readStr(o, ["frankTagBase64Url", "FrankTagBase64Url"], fb);
  return {
    disclosureCiphertext,
    wraps: parseOwnWrapList(wrapsRaw, ctx, FRANKING_MAX_WRAP_ROWS),
    serverFrankReceipt: parseServerFrankReceipt(
      o.serverFrankReceipt ?? o.ServerFrankReceipt,
      ctx,
    ),
    frankTagBase64Url:
      frankTagBase64Url.length > 0 &&
      frankTagBase64Url.length <= FRANKING_MAX_FRANK_TAG_BASE64URL_CHARS
        ? frankTagBase64Url
        : null,
    verificationStatus,
  };
}

export type CreateFrankingReportRequest = {
  persistedMessageUuid: string;
  category: FrankingReportCategory;
  disclosureCiphertext: string;
  wraps?: FrankingDisclosureWrapDto[];
};

/** GET `/api/messaging/franking/reports/{uuid}/disclosure` (frozen HTTP). */
export type FrankingDisclosureDto = {
  disclosureCiphertext: string;
  wraps: FrankingOwnWrapDto[];
  serverFrankReceipt: ServerFrankReceiptDto | null;
  frankTagBase64Url: string | null;
  verificationStatus: FrankingVerificationStatus;
};

/**
 * Message blocks for the reviewer screen. Structural match for FSCP
 * `FscpMessageBlock` — contracts must not import `@flora/fscp`.
 *
 * Encryption mirrors `FscpMediaEncryption`: the legacy `aes-gcm` descriptor and the §11 v2
 * secretstream descriptor. The reviewer labels the block kind and does not decrypt.
 */
export type FrankingReviewedMediaEncryption =
  | {
      algorithm: "aes-gcm";
      keyBase64Url: string;
      nonceBase64Url: string;
    }
  | {
      version: 2;
      algorithm: "xchacha20-poly1305-stream";
      keyBase64Url: string;
      headerBase64Url: string;
      chunkSize: 65536;
      size: number;
    };

export type FrankingReviewedBlock =
  | { kind: "text"; body: string }
  | {
      kind: "voice";
      assetUuid: string;
      durationMs: number;
      waveform: number[];
      contentType: string;
      encryption: FrankingReviewedMediaEncryption;
    }
  | {
      kind: "image";
      assetUuid: string;
      contentType: string;
      encryption: FrankingReviewedMediaEncryption;
    }
  | {
      kind: "video";
      assetUuid: string;
      contentType: string;
      durationMs: number;
      width: number;
      height: number;
      encryption: FrankingReviewedMediaEncryption;
    }
  | { kind: "unknown"; originalKind: string };

/** Fields the complaint tuple lacks for a cryptographic check (untagged v1). */
export type FrankingReviewerMissingField =
  | "frankingKeyBase64Url"
  | "frankTagBase64Url"
  | "serverFrankReceipt";

/** Crypto verdict for the reviewer. `ok` is the boolean the screen binds to. */
export type FrankingReviewerVerdict =
  | { ok: true }
  | { ok: false; reason: "commit-mismatch" | "receipt-signature-invalid" }
  | { ok: false; reason: "unverifiable"; missing: readonly FrankingReviewerMissingField[] };

/** One-call reviewer result: blocks to show + verdict. No crypto types. */
export type FrankingReviewerResult = {
  blocks: readonly FrankingReviewedBlock[] | null;
  verified: FrankingReviewerVerdict;
};

export type FrankingReportStatus =
  | "open"
  | "claimed"
  | "claimedAwaitingDisclosure"
  | "resolved"
  | "rejected";

export type FrankingVerificationStatus = "verifiable" | "unverifiable";

export type FrankingAuditEvent =
  | "wrapCreated"
  | "wrapDestroyed"
  | "claimed"
  | "released"
  | "forwarded"
  | "disclosureFetched"
  | "resolved"
  | "rejected";

export type FrankingResolveDecision = "resolved" | "rejected";

export type FrankingReportMetaDto = {
  reportUuid: string;
  persistedMessageUuid: string;
  conversationUuid: string;
  category: FrankingReportCategory;
  status: FrankingReportStatus;
  claimedBy: string | null;
  claimedAt: string | null;
  createdAt: string;
  viewerAccountCount: number;
  hasDisclosure: boolean;
  verificationStatus: FrankingVerificationStatus;
  reporterUsername: string | null;
  accusedUsername: string | null;
};

export type FrankingQueueDto = {
  items: FrankingReportMetaDto[];
  nextCursor: string | null;
  hasMore: boolean;
};

export type FrankingAuditEventDto = {
  auditUuid: string;
  event: FrankingAuditEvent;
  actorUserUuid: string;
  subjectUserUuid: string | null;
  createdAt: string;
};

export type FrankingAuditDto = {
  viewerAccountCount: number;
  events: FrankingAuditEventDto[];
};

function parseFrankingReportCategory(raw: unknown): FrankingReportCategory | null {
  if (raw === "abuse") return "abuse";
  if (raw === "threats") return "threats";
  if (raw === "spam") return "spam";
  if (raw === "csam") return "csam";
  if (raw === "other") return "other";
  return null;
}

function parseFrankingReportStatus(raw: unknown): FrankingReportStatus | null {
  if (raw === "open") return "open";
  if (raw === "claimed") return "claimed";
  if (raw === "claimedAwaitingDisclosure") return "claimedAwaitingDisclosure";
  if (raw === "resolved") return "resolved";
  if (raw === "rejected") return "rejected";
  return null;
}

function parseFrankingVerificationStatus(raw: unknown): FrankingVerificationStatus | null {
  if (raw === "verifiable") return "verifiable";
  if (raw === "unverifiable") return "unverifiable";
  return null;
}

function parseFrankingAuditEvent(raw: unknown): FrankingAuditEvent | null {
  if (raw === "wrapCreated") return "wrapCreated";
  if (raw === "wrapDestroyed") return "wrapDestroyed";
  if (raw === "claimed") return "claimed";
  if (raw === "released") return "released";
  if (raw === "forwarded") return "forwarded";
  if (raw === "disclosureFetched") return "disclosureFetched";
  if (raw === "resolved") return "resolved";
  if (raw === "rejected") return "rejected";
  return null;
}

function parseFrankingReportMetaItem(raw: unknown, ctx?: ParseContext): FrankingReportMetaDto | null {
  const o = asRecord(raw);
  if (!o) return null;
  const fb = ctx?.onPascalFallback;
  const reportUuid = readStr(o, ["reportUuid", "ReportUuid"], fb);
  if (!reportUuid || reportUuid.length > FRANKING_MAX_UUID_CHARS) return null;

  const category = parseFrankingReportCategory(readStr(o, ["category", "Category"], fb));
  if (!category) return null;

  const status = parseFrankingReportStatus(readStr(o, ["status", "Status"], fb));
  if (!status) return null;

  const verificationStatus = parseFrankingVerificationStatus(
    readStr(o, ["verificationStatus", "VerificationStatus"], fb),
  );
  if (!verificationStatus) return null;

  const persistedMessageUuid = readStr(o, ["persistedMessageUuid", "PersistedMessageUuid"], fb);
  const conversationUuid = readStr(o, ["conversationUuid", "ConversationUuid"], fb);
  const createdAt = readStr(o, ["createdAt", "CreatedAt"], fb);
  if (
    persistedMessageUuid.length > FRANKING_MAX_UUID_CHARS ||
    conversationUuid.length > FRANKING_MAX_UUID_CHARS ||
    createdAt.length > FRANKING_MAX_TIMESTAMP_CHARS
  ) {
    return null;
  }
  const claimedBy = readStr(o, ["claimedBy", "ClaimedBy"], fb);
  const claimedAt = readStr(o, ["claimedAt", "ClaimedAt"], fb);
  const reporterUsername = readStr(o, ["reporterUsername", "ReporterUsername"], fb);
  const accusedUsername = readStr(o, ["accusedUsername", "AccusedUsername"], fb);

  return {
    reportUuid,
    persistedMessageUuid,
    conversationUuid,
    category,
    status,
    claimedBy: claimedBy && claimedBy.length <= FRANKING_MAX_UUID_CHARS ? claimedBy : null,
    claimedAt: claimedAt && claimedAt.length <= FRANKING_MAX_TIMESTAMP_CHARS ? claimedAt : null,
    createdAt,
    viewerAccountCount: readNum(o, ["viewerAccountCount", "ViewerAccountCount"], fb) ?? 0,
    hasDisclosure: readBool(o, ["hasDisclosure", "HasDisclosure"], fb),
    verificationStatus,
    reporterUsername:
      reporterUsername && reporterUsername.length <= FRANKING_MAX_USERNAME_CHARS
        ? reporterUsername
        : null,
    accusedUsername:
      accusedUsername && accusedUsername.length <= FRANKING_MAX_USERNAME_CHARS
        ? accusedUsername
        : null,
  };
}

export function parseFrankingReportMeta(raw: unknown, ctx?: ParseContext): FrankingReportMetaDto {
  const parsed = parseFrankingReportMetaItem(raw, ctx);
  if (!parsed) throw new Error("Некорректный ответ: нет reportUuid заявки franking.");
  return parsed;
}

export function parseFrankingQueue(raw: unknown, ctx?: ParseContext): FrankingQueueDto {
  const o = asRecord(raw);
  if (!o) return { items: [], nextCursor: null, hasMore: false };
  const fb = ctx?.onPascalFallback;
  const itemsRaw = o.items ?? o.Items;
  const items = Array.isArray(itemsRaw)
    ? itemsRaw
        .slice(0, FRANKING_MAX_QUEUE_ITEMS)
        .map((x) => parseFrankingReportMetaItem(x, ctx))
        .filter((x): x is FrankingReportMetaDto => x !== null)
    : [];
  const nextCursor = readStr(o, ["nextCursor", "NextCursor"], fb);
  return {
    items,
    nextCursor:
      nextCursor.length > 0 && nextCursor.length <= FRANKING_MAX_CURSOR_CHARS
        ? nextCursor
        : null,
    hasMore: readBool(o, ["hasMore", "HasMore"], fb),
  };
}

function parseFrankingAuditEventItem(raw: unknown, ctx?: ParseContext): FrankingAuditEventDto | null {
  const o = asRecord(raw);
  if (!o) return null;
  const fb = ctx?.onPascalFallback;
  const auditUuid = readStr(o, ["auditUuid", "AuditUuid"], fb);
  if (!auditUuid || auditUuid.length > FRANKING_MAX_UUID_CHARS) return null;

  const event = parseFrankingAuditEvent(readStr(o, ["event", "Event"], fb));
  if (!event) return null;

  const actorUserUuid = readStr(o, ["actorUserUuid", "ActorUserUuid"], fb);
  if (!actorUserUuid || actorUserUuid.length > FRANKING_MAX_UUID_CHARS) return null;

  const createdAt = readStr(o, ["createdAt", "CreatedAt"], fb);
  if (createdAt.length > FRANKING_MAX_TIMESTAMP_CHARS) return null;
  const subjectUserUuid = readStr(o, ["subjectUserUuid", "SubjectUserUuid"], fb);

  return {
    auditUuid,
    event,
    actorUserUuid,
    subjectUserUuid:
      subjectUserUuid && subjectUserUuid.length <= FRANKING_MAX_UUID_CHARS
        ? subjectUserUuid
        : null,
    createdAt,
  };
}

export function parseFrankingAudit(raw: unknown, ctx?: ParseContext): FrankingAuditDto {
  const o = asRecord(raw) ?? {};
  const fb = ctx?.onPascalFallback;
  const eventsRaw = o.events ?? o.Events;
  const events = Array.isArray(eventsRaw)
    ? eventsRaw
        .slice(0, FRANKING_MAX_AUDIT_EVENTS)
        .map((x) => parseFrankingAuditEventItem(x, ctx))
        .filter((x): x is FrankingAuditEventDto => x !== null)
    : [];
  return {
    viewerAccountCount: readNum(o, ["viewerAccountCount", "ViewerAccountCount"], fb) ?? 0,
    events,
  };
}
