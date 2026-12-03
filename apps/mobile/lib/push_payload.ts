/**
 * FCM/APNs data-message payload allowlist (P7-2 push/deep-link contract).
 *
 * The parser admits four intent kinds and forwards routing identifiers only.
 * `secure_message_v1` (the iOS secure push whose preview is decrypted natively
 * by the notification service extension) maps to the `message` intent and
 * reads the same two UUIDs, keeping the opaque envelope out of JS.
 * User-visible content never crosses this boundary: `messagePreview`, `body`,
 * `text`, `preview`, `encryptedPreview` and any other non-allowlisted key is
 * dropped even when a legacy or foreign payload still carries it.
 *
 * The function is total: malformed input yields `{ kind: "ignore", ... }`
 * instead of throwing into notification listeners.
 */

const UUID_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const TAG_MAX_LENGTH = 128;
const VERSION_MAX_LENGTH = 40;
const CONTROL_CHAR_PATTERN = /[\u0000-\u001F\u007F]/;

export type PushPayloadIgnoreReason = "not_object" | "unknown_type" | "invalid_field";

export type PushPayloadIntent =
  | { kind: "message"; conversationUuid: string; senderUserUuid: string | null }
  | { kind: "notification"; notificationUuid: string | null }
  | {
      kind: "notification_dismiss";
      tag: string | null;
      notificationUuid: string | null;
    }
  | { kind: "app_update"; version: string | null }
  | { kind: "ignore"; reason: PushPayloadIgnoreReason };

type FieldRead =
  | { state: "absent" }
  | { state: "invalid" }
  | { state: "value"; value: string };

type OptionalStringRead = { ok: true; value: string | null } | { ok: false };

function ignore(reason: PushPayloadIgnoreReason): PushPayloadIntent {
  return { kind: "ignore", reason };
}

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  return value as Record<string, unknown>;
}

function readField(record: Record<string, unknown>, key: string): FieldRead {
  if (!Object.prototype.hasOwnProperty.call(record, key)) return { state: "absent" };
  const raw = record[key];
  if (typeof raw !== "string") return { state: "invalid" };
  const value = raw.trim();
  return value.length > 0 ? { state: "value", value } : { state: "invalid" };
}

function normalizeUuid(value: string): string | null {
  return UUID_PATTERN.test(value) ? value.toLowerCase() : null;
}

function readUuid(
  record: Record<string, unknown>,
  key: string,
  required: boolean,
): OptionalStringRead {
  const field = readField(record, key);
  if (field.state === "absent") {
    return required ? { ok: false } : { ok: true, value: null };
  }
  if (field.state === "invalid") return { ok: false };
  const uuid = normalizeUuid(field.value);
  return uuid ? { ok: true, value: uuid } : { ok: false };
}

function readBoundedString(
  record: Record<string, unknown>,
  key: string,
  maxLength: number,
): OptionalStringRead {
  const field = readField(record, key);
  if (field.state === "absent") return { ok: true, value: null };
  if (field.state === "invalid") return { ok: false };
  if (field.value.length > maxLength || CONTROL_CHAR_PATTERN.test(field.value)) {
    return { ok: false };
  }
  return { ok: true, value: field.value };
}

export function parsePushPayload(data: unknown): PushPayloadIntent {
  const record = asRecord(data);
  if (!record) return ignore("not_object");

  const typeField = readField(record, "type");
  if (typeField.state !== "value") return ignore("unknown_type");

  switch (typeField.value.toLowerCase()) {
    // The APNs secure push and the legacy FCM message share one routing shape:
    // only `conversationUuid` and `senderUserUuid` are read, so the same case
    // body serves both and the encrypted preview is never inspected.
    case "message":
    case "secure_message_v1": {
      const conversation = readUuid(record, "conversationUuid", true);
      if (!conversation.ok || conversation.value === null) {
        return ignore("invalid_field");
      }
      const sender = readUuid(record, "senderUserUuid", false);
      if (!sender.ok) return ignore("invalid_field");
      return {
        kind: "message",
        conversationUuid: conversation.value,
        senderUserUuid: sender.value,
      };
    }
    case "notification": {
      const notification = readUuid(record, "notificationUuid", false);
      if (!notification.ok) return ignore("invalid_field");
      return { kind: "notification", notificationUuid: notification.value };
    }
    case "notification_dismiss": {
      const tag = readBoundedString(record, "tag", TAG_MAX_LENGTH);
      const notification = readUuid(record, "notificationUuid", false);
      if (!tag.ok || !notification.ok) return ignore("invalid_field");
      if (tag.value === null && notification.value === null) {
        return ignore("invalid_field");
      }
      return {
        kind: "notification_dismiss",
        tag: tag.value,
        notificationUuid: notification.value,
      };
    }
    case "app_update": {
      const version = readBoundedString(record, "version", VERSION_MAX_LENGTH);
      if (!version.ok) return ignore("invalid_field");
      return { kind: "app_update", version: version.value };
    }
    default:
      return ignore("unknown_type");
  }
}
