/**
 * `flora-api` stub for the P6-2 chat evidence (`bridge_e2e.mjs`).
 *
 * Serves the closed messaging contracts the chat consumes through the shell
 * bridge: unread, conversations, threads, the E2E state/key-backup/public-key
 * routes, the send endpoint and the `/api/auth/signals/stream` upstream. The
 * send endpoint validates the frozen FSCP v1 dual-wire shape (prefix, version,
 * sender, conversation, two recipients, signing fields, franking off) without
 * opening the ciphertext; the signals stream carries the `message` frames the
 * shell edge republishes.
 *
 * `reset("paging")` splits both list endpoints into two cursor pages with
 * cursors that require percent-encoding, for the P6-2j pagination scenario.
 * Every other mode keeps the single-page responses.
 *
 * `/_test/sse` pushes one live `message` frame and adds the matching thread row;
 * `/_test/sse-drop` destroys the open upstream streams so the shell has to
 * reconnect and resync. Both are test-only routes outside the contract.
 */
import { createHash, randomUUID } from "node:crypto";
import http from "node:http";

export const ALICE = "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d";
export const BOB = "22222222-2222-4222-8222-222222222222";
export const BOB_MESSAGE = "77777777-7777-4777-8777-777777777777";
export const MY_MESSAGE = "99999999-9999-4999-8999-999999999999";
export const SENT_TEXT = "Hello from the shell bridge";
/** Thread row the `/_test/sse` frame announces. */
export const LIVE_TEXT = "Live line";
/** Notification row the `/_test/notification` frame adds. */
export const LIVE_NOTIFICATION_TEXT = "Live notification";
export const NOTIFICATION_LIKE = "44444444-4444-4444-8444-444444444444";
export const NOTIFICATION_COMMENT = "55555555-5555-4555-8555-555555555555";
export const NOTIFICATION_FOLLOW = "77777777-7777-4777-8777-777777777777";
export const LIVE_NOTIFICATION = "88888888-8888-4888-8888-888888888888";
/** FSCP bootstrap epoch (`FSCP_BOOTSTRAP_KEY_EPOCH_ID`). */
export const BOOTSTRAP_EPOCH = "00000000-0000-4000-8000-000000000001";
const FLORA_NAMESPACE_DNS_SCOPE = "6ba7b810-9dad-11d1-80b4-00c04fd430c8";
const ACCESS_TOKEN = "p6-2d-access";
const UNREAD = 3;

export function uuidV5(name, namespace = FLORA_NAMESPACE_DNS_SCOPE) {
  const ns = Buffer.from(namespace.replace(/-/g, ""), "hex");
  const hash = createHash("sha1")
    .update(ns)
    .update(Buffer.from(name, "utf8"))
    .digest();
  const bytes = Buffer.from(hash.subarray(0, 16));
  bytes[6] = (bytes[6] & 0x0f) | 0x50;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = bytes.toString("hex");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export function dmConversationUuid(a, b) {
  const [low, high] = [a, b].sort();
  return uuidV5(`${low}|${high}|fscp-dm-v1`);
}

export const BOB_CONVERSATION = dmConversationUuid(ALICE, BOB);
export const CAROL_CONVERSATION = "33333333-3333-4333-8333-333333333333";
export const OLDER_MESSAGE = "55555555-5555-4555-8555-555555555555";
/** Paging cursors deliberately carry characters a query value must escape. */
export const PAGING_CONVERSATIONS_CURSOR = "chats+1/next==";
export const PAGING_MESSAGES_CURSOR = "older+1/msg==";

function decodeWire(wire) {
  if (typeof wire !== "string" || !wire.startsWith("fscp1:")) return null;
  try {
    return JSON.parse(
      Buffer.from(wire.slice("fscp1:".length), "base64url").toString("utf8"),
    );
  } catch {
    return null;
  }
}

/** Why a submitted wire is not the frozen v1 dual envelope, or null. */
function wireProblem(body) {
  if (!body || typeof body !== "object") return "body";
  if (
    typeof body.encryptedForReceiver !== "string" ||
    body.encryptedForReceiver !== body.encryptedForSender
  ) {
    return "dual-wire";
  }
  const envelope = decodeWire(body.encryptedForReceiver);
  if (!envelope) return "wire-prefix";
  if (envelope.version !== 1) return "version";
  if (envelope.senderUserUuid !== ALICE) return "sender";
  if (envelope.conversationUuid !== BOB_CONVERSATION) return "conversation";
  if (!Array.isArray(envelope.recipients) || envelope.recipients.length !== 2) {
    return "recipients";
  }
  if (envelope.frankTagBase64Url != null) return "frank-tag";
  if (!envelope.senderSigningPublicKeyBase64Url) return "signing-key";
  if (!envelope.senderSignatureBase64Url) return "signature";
  if (!envelope.recipients.every((row) => row.recipientKeyEnvelope)) {
    return "recipient-key-envelope";
  }
  return null;
}

function readBody(request) {
  return new Promise((resolve) => {
    const chunks = [];
    request.on("data", (chunk) => chunks.push(chunk));
    request.on("end", () => resolve(Buffer.concat(chunks)));
    request.on("error", () => resolve(Buffer.alloc(0)));
  });
}

/** Minimal multipart parser: `name="…"` fields and one `file` blob. */
function splitBuffer(buffer, delimiter) {
  const parts = [];
  let start = 0;
  for (;;) {
    const index = buffer.indexOf(delimiter, start);
    if (index < 0) {
      parts.push(buffer.subarray(start));
      break;
    }
    parts.push(buffer.subarray(start, index));
    start = index + delimiter.length;
  }
  return parts;
}

function parseMultipart(body, contentType) {
  const match = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(contentType ?? "");
  if (!match) return null;
  const boundary = `--${(match[1] ?? match[2]).trim()}`;
  const prefixed = Buffer.concat([Buffer.from("\r\n"), body]);
  const parts = splitBuffer(prefixed, Buffer.from(`\r\n${boundary}`));
  const fields = {};
  for (const part of parts.slice(1)) {
    if (part.subarray(0, 2).equals(Buffer.from("--"))) break;
    const headerEnd = part.indexOf("\r\n\r\n");
    if (headerEnd < 0) continue;
    const headerText = part.subarray(0, headerEnd).toString("utf8");
    const raw = part.subarray(headerEnd + 4);
    const content = raw;
    const name = /name="([^"]+)"/i.exec(headerText)?.[1];
    if (!name) continue;
    const type =
      /content-type:\s*([^\r\n]+)/i.exec(headerText)?.[1]?.trim() ?? null;
    fields[name] = { content, contentType: type };
  }
  return fields;
}

export function startStub() {
  const requests = [];
  const reads = new Set();
  const streams = new Set();
  const state = {
    mode: "fresh",
    e2e: "not_initialized",
    ownKey: null,
    legacyDeviceUuid: null,
    devices: [],
    recoveryEnvelopes: new Map(),
    resetRequestId: "88888888-8888-4888-8888-888888888888",
    sent: [],
    wires: [],
    voices: new Map(),
    images: new Map(),
    videos: new Map(),
    liveThread: [],
    notifications: [],
    sseConnects: 0,
  };
  const json = (response, status, value) => {
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(value));
  };
  const defaultNotifications = () => [
    {
      notificationUuid: NOTIFICATION_LIKE,
      type: "like",
      category: "social",
      text: "Alice liked your post",
      createdAt: "2026-11-24T10:00:00.000Z",
      isRead: false,
      postUuid: BOB_MESSAGE,
      commentUuid: null,
    },
    {
      notificationUuid: NOTIFICATION_COMMENT,
      type: "comment",
      category: "social",
      text: "Bob commented on your post",
      createdAt: "2026-11-24T09:30:00.000Z",
      isRead: false,
      postUuid: BOB_MESSAGE,
      commentUuid: "66666666-6666-4666-8666-666666666666",
    },
    {
      notificationUuid: NOTIFICATION_FOLLOW,
      type: "follow",
      category: "social",
      text: "Carol started following you",
      createdAt: "2026-11-23T18:00:00.000Z",
      isRead: true,
      postUuid: null,
      commentUuid: null,
    },
  ];
  const unreadCount = () =>
    state.notifications.filter((item) => !item.isRead).length;
  const broadcast = (frame) => {
    let delivered = 0;
    for (const stream of streams) {
      if (!stream.destroyed) {
        stream.write(frame);
        delivered += 1;
      }
    }
    return delivered;
  };
  const baseThread = () => [
    {
      messageUuid: BOB_MESSAGE,
      senderUserUuid: BOB,
      encryptedForMe: "ZmxjcC13aXJl",
      content: null,
      createdAt: "2026-11-24T10:00:00Z",
      isRead: false,
      isFromMe: false,
      voiceAssetUuids: [],
      imageAssetUuids: [],
      videoAssetUuids: [],
      serverFrankReceipt: null,
      frankTagBase64Url: null,
    },
    {
      messageUuid: MY_MESSAGE,
      senderUserUuid: ALICE,
      encryptedForMe: null,
      content: "Hello Bob",
      createdAt: "2026-11-24T09:58:00Z",
      isRead: true,
      isFromMe: true,
      voiceAssetUuids: [],
      imageAssetUuids: [],
      videoAssetUuids: [],
      serverFrankReceipt: null,
      frankTagBase64Url: null,
    },
  ];
  // Paging-only older line: the single-page scenarios keep their two messages.
  const olderMessage = () => ({
    messageUuid: OLDER_MESSAGE,
    senderUserUuid: BOB,
    encryptedForMe: null,
    content: "Paging older line",
    createdAt: "2026-11-24T09:50:00Z",
    isRead: true,
    isFromMe: false,
    voiceAssetUuids: [],
    imageAssetUuids: [],
    videoAssetUuids: [],
    serverFrankReceipt: null,
    frankTagBase64Url: null,
  });
  const threadPage = (cursor) => {
    const items = [
      ...state.liveThread.slice().reverse(),
      ...state.sent
        .slice()
        .reverse()
        .map((message) => message.item),
      ...baseThread(),
    ];
    if (state.mode !== "paging") {
      return { items, nextCursor: null, hasMore: false };
    }
    const paged = [...items, olderMessage()];
    if (cursor === null) {
      return {
        items: paged.slice(0, 2),
        nextCursor: PAGING_MESSAGES_CURSOR,
        hasMore: true,
      };
    }
    if (cursor === PAGING_MESSAGES_CURSOR) {
      return {
        items: paged.slice(2),
        nextCursor: null,
        hasMore: false,
      };
    }
    return null;
  };
  const conversationsPage = (cursor) => {
    const live = state.liveThread.at(-1);
    const last = live ?? state.sent.at(-1)?.item;
    const items = [
      {
        conversationUuid: BOB_CONVERSATION,
        otherUserUuid: BOB,
        otherUsername: "bob",
        otherDisplayName: "Bob",
        otherAvatarUuid: null,
        lastMessageEncryptedForMe: last
          ? (last.encryptedForMe ?? null)
          : "ZmxjcC13aXJl",
        lastMessageContent: live ? LIVE_TEXT : null,
        lastMessageAt: last ? last.createdAt : "2026-11-24T10:00:00Z",
        lastMessageIsFromMe: Boolean(last) && last.senderUserUuid === ALICE,
        lastMessageIsRead: Boolean(last),
        unreadCount: reads.size > 0 || last ? 0 : UNREAD,
        otherUserIsOnline: true,
        otherUserLastSeenAt: "2026-11-24T09:59:00Z",
      },
      {
        conversationUuid: CAROL_CONVERSATION,
        otherUserUuid: "44444444-4444-4444-8444-444444444444",
        otherUsername: "carol",
        otherDisplayName: "Carol",
        otherAvatarUuid: null,
        lastMessageEncryptedForMe: null,
        lastMessageContent: "See you soon",
        lastMessageAt: "2026-11-23T18:30:00Z",
        lastMessageIsFromMe: true,
        lastMessageIsRead: true,
        unreadCount: 0,
        otherUserIsOnline: false,
        otherUserLastSeenAt: null,
      },
    ];
    if (state.mode !== "paging") {
      return { items, nextCursor: null, hasMore: false };
    }
    if (cursor === null) {
      return {
        items: items.slice(0, 1),
        nextCursor: PAGING_CONVERSATIONS_CURSOR,
        hasMore: true,
      };
    }
    if (cursor === PAGING_CONVERSATIONS_CURSOR) {
      return {
        items: items.slice(1),
        nextCursor: null,
        hasMore: false,
      };
    }
    return null;
  };
  const server = http.createServer(async (request, response) => {
    const url = new URL(request.url, "http://stub");
    const pathname = url.pathname;
    const cursor = url.searchParams.get("cursor");
    const entry = {
      method: request.method,
      url: request.url,
      cursor,
      authorization: request.headers.authorization ?? "",
      origin: request.headers.origin ?? "",
      cookie: request.headers.cookie ?? "",
    };
    requests.push(entry);
    const body = await readBody(request);
    if (pathname === "/_test/sse") {
      let parsed = null;
      try {
        parsed = JSON.parse(body);
      } catch {
        parsed = null;
      }
      const conversationUuid = parsed?.conversationUuid ?? BOB_CONVERSATION;
      const senderUserUuid = parsed?.senderUserUuid ?? BOB;
      if (conversationUuid === BOB_CONVERSATION) {
        state.liveThread.push({
          messageUuid: parsed?.messageUuid ?? randomUUID(),
          senderUserUuid,
          encryptedForMe: null,
          content: LIVE_TEXT,
          createdAt: parsed?.sentAt ?? new Date().toISOString(),
          isRead: true,
          isFromMe: false,
          voiceAssetUuids: [],
          imageAssetUuids: [],
          videoAssetUuids: [],
          serverFrankReceipt: null,
          frankTagBase64Url: null,
        });
      }
      const frame = `event: message\ndata: ${JSON.stringify({
        conversationUuid,
        senderUserUuid,
        sentAt: parsed?.sentAt ?? new Date().toISOString(),
        kind: "dm",
      })}\n\n`;
      let delivered = 0;
      for (const stream of streams) {
        if (!stream.destroyed) {
          stream.write(frame);
          delivered += 1;
        }
      }
      json(response, 200, { delivered });
      return;
    }
    if (pathname === "/_test/sse-drop") {
      const dropped = streams.size;
      for (const stream of streams) stream.destroy();
      streams.clear();
      json(response, 200, { dropped });
      return;
    }
    if (pathname === "/_test/notification") {
      let parsed = null;
      try {
        parsed = JSON.parse(body);
      } catch {
        parsed = null;
      }
      const item = {
        notificationUuid: parsed?.notificationUuid ?? LIVE_NOTIFICATION,
        type: parsed?.type ?? "mention",
        category: "social",
        text: parsed?.text ?? LIVE_NOTIFICATION_TEXT,
        createdAt: parsed?.createdAt ?? new Date().toISOString(),
        isRead: false,
        postUuid: null,
        commentUuid: null,
      };
      state.notifications.unshift(item);
      const delivered = broadcast(
        `event: notification\ndata: ${JSON.stringify({
          notificationUuid: item.notificationUuid,
          type: item.type,
          category: item.category,
          text: item.text,
          createdAt: item.createdAt,
          actorUserUuid: BOB,
          postUuid: null,
          commentUuid: null,
          update: null,
        })}\n\n`,
      );
      json(response, 200, { delivered, unreadCount: unreadCount() });
      return;
    }
    if (pathname === "/_test/notification-removed") {
      let parsed = null;
      try {
        parsed = JSON.parse(body);
      } catch {
        parsed = null;
      }
      const notificationUuid = parsed?.notificationUuid ?? LIVE_NOTIFICATION;
      state.notifications = state.notifications.filter(
        (item) => item.notificationUuid !== notificationUuid,
      );
      const delivered = broadcast(
        `event: notification_removed\ndata: ${JSON.stringify({
          notificationUuid,
          groupKey: null,
        })}\n\n`,
      );
      json(response, 200, { delivered, unreadCount: unreadCount() });
      return;
    }
    if (request.headers.authorization !== `Bearer ${ACCESS_TOKEN}`) {
      json(response, 401, { error: "stub" });
      return;
    }
    if (pathname === "/api/auth/me") {
      json(response, 200, {
        userUuid: ALICE,
        username: "alice",
        displayName: "Alice",
        status: "",
        phone: "",
        email: "alice@example.org",
        followersCount: 1,
        followingCount: 2,
        accountBlocked: false,
      });
      return;
    }
    if (pathname === "/api/auth/signals/stream") {
      response.writeHead(200, {
        "content-type": "text/event-stream",
        "cache-control": "no-cache",
        connection: "keep-alive",
      });
      response.write(
        `event: connected\ndata: ${JSON.stringify({ connectionId: randomUUID() })}\n\n`,
      );
      state.sseConnects += 1;
      streams.add(response);
      request.on("close", () => streams.delete(response));
      return;
    }
    if (pathname === "/api/messaging/e2e/state") {
      json(response, 200, {
        state: state.e2e,
        freeze: false,
        updatedAt: "2026-11-24T10:00:00Z",
      });
      return;
    }
    if (pathname === "/api/messaging/e2e/key-backup") {
      if (request.method === "GET") {
        if (state.mode === "recover") {
          // Recovery metadata only: the target cannot open the ciphertext, it
          // needs the primary epoch id to enroll its pending identity.
          json(response, 200, {
            version: 1,
            backupRevision: 1,
            backupKeyId: "11111111-1111-4111-8111-111111111111",
            userUuid: ALICE,
            primaryKeyEpochId: BOOTSTRAP_EPOCH,
            epochSetRevision: 1,
            epochSetHashBase64Url: "c3R1Yi1lcG9jaC1zZXQtaGFzaA",
            kdf: {
              algorithm: "argon2id",
              memoryKib: 65536,
              iterations: 3,
              parallelism: 1,
            },
            aead: { algorithm: "aes-256-gcm", nonceBase64Url: "c3R1Yg" },
            ciphertextBase64Url: "c3R1Yg",
          });
          return;
        }
        // No openable password backup in this evidence: the restore UI is
        // exercised, the Argon2id open itself is covered by the kernel fixtures.
        json(response, 404, { error: "Key backup not found." });
      } else {
        response.writeHead(204);
        response.end();
      }
      return;
    }
    if (
      request.method === "POST" &&
      pathname === "/api/messaging/e2e/unlock-complete/challenge"
    ) {
      json(response, 200, {
        challengeId: randomUUID(),
        resetRequestId: state.resetRequestId,
        expiresAt: "2026-11-26T12:10:00Z",
        canonicalPayloadPreview: "stub unlock-complete",
      });
      return;
    }
    if (
      request.method === "POST" &&
      pathname === "/api/messaging/e2e/unlock-complete"
    ) {
      let parsed = null;
      try {
        parsed = JSON.parse(body);
      } catch {
        parsed = null;
      }
      const row = state.devices.find(
        (entry) =>
          entry.signingPublicKeyBase64Url ===
            parsed?.newDeviceSigningPublicKeyBase64Url &&
          entry.agreementPublicKeyBase64Url ===
            parsed?.newDeviceAgreementPublicKeyBase64Url,
      );
      entry.unlockComplete = {
        row: row?.deviceUuid ?? null,
        recoveredEpochs: Array.isArray(parsed?.recoveredKeyEpochIds)
          ? parsed.recoveredKeyEpochIds.length
          : 0,
        epochSetHash: parsed?.keyBackup?.epochSetHashBase64Url ?? null,
        proof: parsed?.trustedDeviceApprovalToken ?? null,
      };
      if (!row) {
        json(response, 404, { error: "unknown recovery target" });
        return;
      }
      row.status = "Active";
      state.e2e = "active";
      response.writeHead(204);
      response.end();
      return;
    }
    if (
      (request.method === "PUT" || request.method === "POST") &&
      pathname === "/api/auth/me/e2e-public-key"
    ) {
      let parsed = null;
      try {
        parsed = JSON.parse(body);
      } catch {
        parsed = null;
      }
      if (!parsed || typeof parsed.publicKeyBase64 !== "string") {
        json(response, 400, { error: "bad public key" });
        return;
      }
      entry.publicKeyBytes = Buffer.from(
        parsed.publicKeyBase64,
        "base64url",
      ).length;
      state.ownKey = parsed.publicKeyBase64;
      state.e2e = "active";
      const deviceUuid = randomUUID();
      state.legacyDeviceUuid = deviceUuid;
      json(response, 200, { message: "saved", deviceUuid });
      return;
    }
    const devicesRoute =
      /^\/api\/messaging\/e2e\/epochs\/([0-9a-f-]{36})\/devices(\/.*)?$/.exec(
        pathname,
      );
    if (devicesRoute) {
      const epoch = devicesRoute[1];
      const suffix = devicesRoute[2] ?? "";
      const rows = state.devices.filter((row) => row.keyEpochId === epoch);
      if (suffix === "" && request.method === "GET") {
        json(response, 200, rows);
        return;
      }
      if (suffix === "/migrate-legacy" && request.method === "POST") {
        let parsed = null;
        try {
          parsed = JSON.parse(body);
        } catch {
          parsed = null;
        }
        if (
          !parsed ||
          typeof parsed.signingPublicKeyBase64Url !== "string" ||
          typeof parsed.agreementPublicKeyBase64Url !== "string"
        ) {
          json(response, 400, { error: "bad device keys" });
          return;
        }
        if (rows.length > 0) {
          json(response, 409, { error: "epoch already registered" });
          return;
        }
        const deviceUuid = state.legacyDeviceUuid ?? randomUUID();
        state.devices.push({
          deviceUuid,
          keyEpochId: epoch,
          displayName: parsed.displayName ?? "",
          signingPublicKeyBase64Url: parsed.signingPublicKeyBase64Url,
          agreementPublicKeyBase64Url: parsed.agreementPublicKeyBase64Url,
          status: "Active",
          createdAt: "2026-11-26T10:00:00Z",
        });
        json(response, 200, { deviceUuid });
        return;
      }
      if (suffix === "/pending" && request.method === "POST") {
        let parsed = null;
        try {
          parsed = JSON.parse(body);
        } catch {
          parsed = null;
        }
        if (
          !parsed ||
          typeof parsed.signingPublicKeyBase64Url !== "string" ||
          typeof parsed.agreementPublicKeyBase64Url !== "string"
        ) {
          json(response, 400, { error: "bad device keys" });
          return;
        }
        const deviceUuid = randomUUID();
        state.devices.push({
          deviceUuid,
          keyEpochId: epoch,
          displayName: parsed.displayName ?? "",
          signingPublicKeyBase64Url: parsed.signingPublicKeyBase64Url,
          agreementPublicKeyBase64Url: parsed.agreementPublicKeyBase64Url,
          status: "Pending",
          createdAt: "2026-11-26T10:00:00Z",
        });
        json(response, 200, { deviceUuid });
        return;
      }
      const approve = /^\/([0-9a-f-]{36})\/approve$/.exec(suffix);
      if (approve && request.method === "POST") {
        const deviceUuid = approve[1];
        const row = state.devices.find(
          (entry) =>
            entry.deviceUuid === deviceUuid && entry.keyEpochId === epoch,
        );
        if (!row) {
          json(response, 404, { error: "unknown device" });
          return;
        }
        row.status = "Active";
        json(response, 200, {
          deviceUuid,
          trustedDeviceApprovalToken: "stub-approval-token",
        });
        return;
      }
      const recover = /^\/([0-9a-f-]{36})\/recover-key$/.exec(suffix);
      if (recover) {
        const deviceUuid = recover[1];
        const row = state.devices.find(
          (entry) =>
            entry.deviceUuid === deviceUuid && entry.keyEpochId === epoch,
        );
        if (!row || !["Pending", "Active"].includes(row.status)) {
          json(response, 404, { error: "unknown recovery target" });
          return;
        }
        if (request.method === "POST") {
          let parsed = null;
          try {
            parsed = JSON.parse(body);
          } catch {
            parsed = null;
          }
          const envelope = parsed?.envelope;
          if (
            !envelope ||
            typeof envelope !== "object" ||
            typeof envelope.recoveryRequestId !== "string"
          ) {
            json(response, 400, { error: "bad recovery envelope" });
            return;
          }
          const stored = {
            envelope,
            sourceDeviceUuid: envelope.sourceDeviceUuid ?? "",
            recoveryRequestId: envelope.recoveryRequestId,
            createdAt: "2026-11-26T11:00:00Z",
            expiresAt: "2026-11-26T11:15:00Z",
            trustedDeviceApprovalToken:
              typeof parsed.trustedDeviceApprovalToken === "string" &&
              parsed.trustedDeviceApprovalToken.length > 0
                ? parsed.trustedDeviceApprovalToken
                : undefined,
          };
          state.recoveryEnvelopes.set(deviceUuid, stored);
          json(response, 200, {
            recoveryRequestId: stored.recoveryRequestId,
            expiresAt: stored.expiresAt,
          });
          return;
        }
        const stored = state.recoveryEnvelopes.get(deviceUuid);
        if (!stored) {
          json(response, 404, { error: "no recovery envelope" });
          return;
        }
        json(response, 200, {
          envelope: stored.envelope,
          sourceDeviceUuid: stored.sourceDeviceUuid,
          recoveryRequestId: stored.recoveryRequestId,
          createdAt: stored.createdAt,
          expiresAt: stored.expiresAt,
          ...(stored.trustedDeviceApprovalToken
            ? { trustedDeviceApprovalToken: stored.trustedDeviceApprovalToken }
            : {}),
        });
        return;
      }
      json(response, 404, { error: "unknown device route" });
      return;
    }
    const peerKey =
      /^\/api\/auth\/users\/([0-9a-f-]{36})\/e2e-public-key$/.exec(pathname);
    if (peerKey) {
      if (!state.ownKey) {
        json(response, 404, { error: "no key" });
        return;
      }
      // Any valid 32-byte X25519 key works for the structural evidence; the
      // two-identity envelope round-trip lives in the Rust kernel tests.
      json(response, 200, {
        publicKeyBase64: state.ownKey,
        deviceUuid: randomUUID(),
      });
      return;
    }
    if (pathname === "/api/auth/notifications") {
      json(response, 200, state.notifications);
      return;
    }
    if (pathname === "/api/auth/notifications/unread-count") {
      json(response, 200, { unreadCount: unreadCount() });
      return;
    }
    if (pathname === "/api/messaging/unread-count") {
      json(response, 200, {
        unreadCount: reads.size > 0 || state.sent.length > 0 ? 0 : UNREAD,
      });
      return;
    }
    if (
      pathname === "/api/messaging/voice-assets" &&
      request.method === "POST"
    ) {
      const fields = parseMultipart(body, request.headers["content-type"]);
      const file = fields?.file;
      const toUserUuid = fields?.toUserUuid?.content?.toString("utf8") ?? "";
      const durationMs = Number.parseInt(
        fields?.durationMs?.content?.toString("utf8") ?? "0",
        10,
      );
      entry.multipart = {
        toUserUuid,
        durationMs,
        bytes: file?.content?.length ?? 0,
        contentType: file?.contentType ?? null,
      };
      if (
        !file ||
        !file.content.length ||
        toUserUuid !== BOB ||
        !(durationMs > 0)
      ) {
        json(response, 400, { error: "voice upload" });
        return;
      }
      const contentType = (file.contentType ?? "audio/webm")
        .split(";")[0]
        ?.trim();
      const voiceAssetUuid = randomUUID();
      state.voices.set(voiceAssetUuid, {
        bytes: file.content,
        contentType,
        durationMs,
        toUserUuid,
      });
      json(response, 200, { voiceAssetUuid, contentType, durationMs });
      return;
    }
    const voiceAsset = /^\/api\/messaging\/voice-assets\/([0-9a-f-]{36})$/.exec(
      pathname,
    );
    if (voiceAsset && request.method === "GET") {
      const asset = state.voices.get(voiceAsset[1]);
      if (!asset) {
        json(response, 404, { error: "no asset" });
        return;
      }
      response.writeHead(200, {
        "content-type": "application/octet-stream",
        "cache-control": "private, no-store",
        "content-disposition": "attachment",
        "content-security-policy": "sandbox; frame-ancestors 'none'",
        "referrer-policy": "no-referrer",
        "x-content-type-options": "nosniff",
        "x-flora-voice-content-type": asset.contentType,
        "x-flora-voice-duration-ms": String(asset.durationMs),
      });
      response.end(asset.bytes);
      return;
    }
    if (
      pathname === "/api/messaging/image-assets" &&
      request.method === "POST"
    ) {
      const fields = parseMultipart(body, request.headers["content-type"]);
      const file = fields?.file;
      const toUserUuid = fields?.toUserUuid?.content?.toString("utf8") ?? "";
      const declaredType = fields?.contentType?.content?.toString("utf8") ?? "";
      entry.multipart = {
        toUserUuid,
        contentType: declaredType,
        bytes: file?.content?.length ?? 0,
        fileContentType: file?.contentType ?? null,
      };
      if (!file || !file.content.length || toUserUuid !== BOB) {
        json(response, 400, { error: "image upload" });
        return;
      }
      if (!declaredType.startsWith("image/")) {
        json(response, 400, { error: "image content type" });
        return;
      }
      const imageAssetUuid = randomUUID();
      state.images.set(imageAssetUuid, {
        bytes: file.content,
        contentType: declaredType.split(";")[0].trim(),
        toUserUuid,
      });
      json(response, 200, {
        imageAssetUuid,
        contentType: declaredType.split(";")[0].trim(),
      });
      return;
    }
    const imageAsset = /^\/api\/messaging\/image-assets\/([0-9a-f-]{36})$/.exec(
      pathname,
    );
    if (imageAsset && request.method === "GET") {
      const asset = state.images.get(imageAsset[1]);
      if (!asset) {
        json(response, 404, { error: "no asset" });
        return;
      }
      response.writeHead(200, {
        "content-type": "application/octet-stream",
        "cache-control": "private, no-store",
        "content-disposition": "attachment",
        "content-security-policy": "sandbox; frame-ancestors 'none'",
        "referrer-policy": "no-referrer",
        "x-content-type-options": "nosniff",
        "x-flora-image-content-type": asset.contentType,
      });
      response.end(asset.bytes);
      return;
    }
    if (
      pathname === "/api/messaging/video-assets" &&
      request.method === "POST"
    ) {
      const fields = parseMultipart(body, request.headers["content-type"]);
      const file = fields?.file;
      const toUserUuid = fields?.toUserUuid?.content?.toString("utf8") ?? "";
      const declaredType = fields?.contentType?.content?.toString("utf8") ?? "";
      const durationMs = Number.parseInt(
        fields?.durationMs?.content?.toString("utf8") ?? "0",
        10,
      );
      entry.multipart = {
        toUserUuid,
        contentType: declaredType,
        durationMs,
        bytes: file?.content?.length ?? 0,
        fileContentType: file?.contentType ?? null,
      };
      if (
        !file ||
        !file.content.length ||
        toUserUuid !== BOB ||
        !(durationMs >= 0)
      ) {
        json(response, 400, { error: "video upload" });
        return;
      }
      if (!declaredType.startsWith("video/")) {
        json(response, 400, { error: "video content type" });
        return;
      }
      const videoAssetUuid = randomUUID();
      state.videos.set(videoAssetUuid, {
        bytes: file.content,
        contentType: declaredType.split(";")[0].trim(),
        durationMs,
        toUserUuid,
      });
      json(response, 200, {
        videoAssetUuid,
        contentType: declaredType.split(";")[0].trim(),
      });
      return;
    }
    const videoAsset = /^\/api\/messaging\/video-assets\/([0-9a-f-]{36})$/.exec(
      pathname,
    );
    if (videoAsset && request.method === "GET") {
      const asset = state.videos.get(videoAsset[1]);
      if (!asset) {
        json(response, 404, { error: "no asset" });
        return;
      }
      response.writeHead(200, {
        "content-type": "application/octet-stream",
        "cache-control": "private, no-store",
        "content-disposition": "attachment",
        "content-security-policy": "sandbox; frame-ancestors 'none'",
        "referrer-policy": "no-referrer",
        "x-content-type-options": "nosniff",
        "x-flora-video-content-type": asset.contentType,
      });
      response.end(asset.bytes);
      return;
    }
    if (pathname === "/api/messaging/conversations") {
      const page = conversationsPage(cursor);
      if (!page) {
        json(response, 400, { error: "unknown cursor" });
        return;
      }
      json(response, 200, page);
      return;
    }
    if (
      pathname === `/api/messaging/conversations/${BOB_CONVERSATION}/messages`
    ) {
      if (request.method === "POST") {
        let parsed = null;
        try {
          parsed = JSON.parse(body);
        } catch {
          parsed = null;
        }
        const problem = wireProblem(parsed);
        entry.wireProblem = problem ?? "none";
        if (problem) {
          json(response, 400, { error: problem });
          return;
        }
        const voiceAssetUuids = Array.isArray(parsed.voiceAssetUuids)
          ? parsed.voiceAssetUuids.filter((uuid) => typeof uuid === "string")
          : [];
        if (
          voiceAssetUuids.length > 0 &&
          !voiceAssetUuids.every((uuid) => state.voices.has(uuid))
        ) {
          entry.voiceBinding = "unknown-asset";
          json(response, 400, { error: "voice asset is not uploaded" });
          return;
        }
        entry.voiceBinding = voiceAssetUuids.length > 0 ? "bound" : "none";
        const imageAssetUuids = Array.isArray(parsed.imageAssetUuids)
          ? parsed.imageAssetUuids.filter((uuid) => typeof uuid === "string")
          : [];
        if (
          imageAssetUuids.length > 0 &&
          !imageAssetUuids.every((uuid) => state.images.has(uuid))
        ) {
          entry.imageBinding = "unknown-asset";
          json(response, 400, { error: "image asset is not uploaded" });
          return;
        }
        entry.imageBinding = imageAssetUuids.length > 0 ? "bound" : "none";
        const videoAssetUuids = Array.isArray(parsed.videoAssetUuids)
          ? parsed.videoAssetUuids.filter((uuid) => typeof uuid === "string")
          : [];
        if (
          videoAssetUuids.length > 0 &&
          !videoAssetUuids.every((uuid) => state.videos.has(uuid))
        ) {
          entry.videoBinding = "unknown-asset";
          json(response, 400, { error: "video asset is not uploaded" });
          return;
        }
        entry.videoBinding = videoAssetUuids.length > 0 ? "bound" : "none";
        const createdAt = new Date().toISOString();
        const messageUuid = randomUUID();
        const item = {
          messageUuid,
          senderUserUuid: ALICE,
          encryptedForMe: parsed.encryptedForSender,
          content: null,
          createdAt,
          isRead: true,
          isFromMe: true,
          voiceAssetUuids,
          imageAssetUuids,
          videoAssetUuids,
          serverFrankReceipt: null,
          frankTagBase64Url: null,
        };
        state.sent.push({ item, wire: parsed.encryptedForReceiver });
        state.wires.push({
          messageUuid,
          bytes: Buffer.from(
            parsed.encryptedForReceiver.slice("fscp1:".length),
            "base64url",
          ).length,
        });
        json(response, 200, {
          messageUuid,
          createdAt,
          encryptedForMe: parsed.encryptedForSender,
        });
        return;
      }
      const page = threadPage(cursor);
      if (!page) {
        json(response, 400, { error: "unknown cursor" });
        return;
      }
      json(response, 200, page);
      return;
    }
    if (
      request.method === "POST" &&
      pathname === `/api/messaging/conversations/${BOB_CONVERSATION}/read`
    ) {
      reads.add(BOB_CONVERSATION);
      response.writeHead(204);
      response.end();
      return;
    }
    json(response, 404, { error: "stub" });
  });
  return {
    server,
    requests,
    state,
    /** Adds one pending device to the epoch, as another client would. */
    seedPendingDevice: (displayName = "Test phone") => {
      const deviceUuid = randomUUID();
      state.devices.push({
        deviceUuid,
        keyEpochId: BOOTSTRAP_EPOCH,
        displayName,
        signingPublicKeyBase64Url: Buffer.alloc(32, 9).toString("base64url"),
        agreementPublicKeyBase64Url: Buffer.alloc(32, 8).toString("base64url"),
        status: "Pending",
        createdAt: "2026-11-26T10:00:00Z",
      });
      return deviceUuid;
    },
    /**
     * Switches the account into the `recovering` FSM with recovery metadata,
     * as a verified password reset would: the next browser cannot open the old
     * backup and has to enroll a pending device.
     */
    beginRecovery: () => {
      state.mode = "recover";
      state.e2e = "recovering";
    },
    reset: (mode = "fresh") => {
      reads.clear();
      requests.length = 0;
      for (const stream of streams) stream.destroy();
      streams.clear();
      state.mode = mode;
      state.e2e =
        mode === "backup"
          ? "active"
          : mode === "recover"
            ? "recovering"
            : "not_initialized";
      state.ownKey =
        mode === "backup" ? Buffer.alloc(32, 7).toString("base64url") : null;
      state.legacyDeviceUuid = null;
      state.devices.length = 0;
      state.recoveryEnvelopes.clear();
      state.sent.length = 0;
      state.wires.length = 0;
      state.voices.clear();
      state.images.clear();
      state.videos.clear();
      state.liveThread.length = 0;
      state.notifications = defaultNotifications();
      state.sseConnects = 0;
    },
  };
}
