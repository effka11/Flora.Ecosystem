/**
 * Wasm-backed FCS-2 session wrapper, `FSCP_V2` slices 6a/6b: durable open, device material, the
 * frozen v2 error surface, PQXDH session establishment and the typed DM send/receive surface.
 *
 * This is the thin typed wrapper over the `FscpV2Handle` class the `flora-client-web` `fscp,fcs2`
 * artifact exposes (`flora_client_web/src/web/fscp_v2_facade.rs`, mod `wasm`). It mirrors v1
 * [`initFscpFacade`](./wasm.ts) mechanics — load the glue, forward calls, normalize a numeric wasm
 * throw into a typed error — and adds nothing on top. Wire assembly, session establishment,
 * signing, decryption, the replay gate and every key stay in Rust; there is no TypeScript crypto.
 *
 * # Handles
 *
 * {@link newFscpV2} opens a realm-local handle (`new`): a reload starts empty. {@link initFscpV2}
 * opens the durable handle (`open`): it restores the sealed `fscp.v2` envelope of the origin
 * namespace and pairs the handle with the store {@link FscpV2Facade.persist} writes through.
 *
 * # Slice boundary
 *
 * Durability, persistence, device material, outbound/inbound PQXDH establishment, one DM send and
 * one DM receive. Every request and answer is a closed camelCase object mirroring the Rust
 * `WebV2*` structs; this module only serializes requests and parses answers. v2 groups, backups
 * and organizer state stay outside this wrapper.
 *
 * # Errors
 *
 * Every fallible wasm entry throws a stable numeric code; the wrapper converts it to
 * {@link FscpV2FacadeError} with `code` set. The numbers are frozen and mirror
 * [`FSCP_V2_FACADE_ERROR_CODES`] (source of truth: `WebFscpV2FacadeErrorCode` in
 * `flora_client_web/src/web/fscp_v2_facade.rs`). A load or a build without `fcs2` carries
 * `code: null`. An answer that is not the closed object the facade expects fails with `malformed`.
 *
 * The user-facing text of a decrypt-class failure is the shared v1
 * [`FSCP_DECRYPT_ERROR_TEXT`](./wasm.ts); call {@link fscpV2DecryptErrorText} so only the v2
 * decrypt codes (`receive`, `crypto`) map onto it.
 */

import { FSCP_DECRYPT_ERROR_TEXT, type FscpWasmGlue, type FscpWasmV2Handle } from "./wasm.js";

/** Frozen numeric error codes thrown by `FscpV2Handle`; source of truth is the Rust enum. */
export const FSCP_V2_FACADE_ERROR_CODES = Object.freeze({
  /** The owner gate, the sealed store or a vault/DEK/AEAD operation failed. */
  store: 1,
  /** The device-material spec is malformed or the material could not be produced. */
  material: 2,
  /** Session establishment failed. */
  session: 3,
  /** Building or signing a DM failed. */
  send: 4,
  /** Gating, verifying or decrypting an inbound DM failed. */
  receive: 5,
  /** The recipient bundle is malformed or unusable. */
  bundle: 6,
  /** A request or an answer is not the closed object the facade expects. */
  malformed: 7,
  /** A cryptographic primitive failed. */
  crypto: 8,
  /** The store holds no v2 device material for this device and epoch. */
  missingDeviceMaterial: 9,
} as const);

/** Union of the known stable v2 codes; a newer wasm build may report a number outside it. */
export type FscpV2FacadeErrorCode =
  (typeof FSCP_V2_FACADE_ERROR_CODES)[keyof typeof FSCP_V2_FACADE_ERROR_CODES];

/**
 * v2 codes that are a decrypt-class failure (`fscp_v2.md` §16).
 *
 * `receive` is the gated read path and `crypto` is a primitive failure inside it; both end at the
 * canonical decrypt text. Build, store, session, material and bundle codes keep their typed flows
 * and are absent.
 */
export const FSCP_V2_DECRYPT_ERROR_CODES: readonly number[] = Object.freeze([
  FSCP_V2_FACADE_ERROR_CODES.receive,
  FSCP_V2_FACADE_ERROR_CODES.crypto,
]);

/**
 * UI text for a v2 facade failure, or `null` when the code belongs to a typed flow.
 *
 * Returns the shared [`FSCP_DECRYPT_ERROR_TEXT`](./wasm.ts) for `receive` (5) and `crypto` (8);
 * `null` for `code: null`, any other code and any code newer than this wrapper.
 */
export function fscpV2DecryptErrorText(code: number | null | undefined): string | null {
  if (typeof code !== "number") return null;
  return FSCP_V2_DECRYPT_ERROR_CODES.includes(code) ? FSCP_DECRYPT_ERROR_TEXT : null;
}

/** v2 facade failure: a stable numeric `code`, or `null` for a load/ABI/missing-class failure. */
export class FscpV2FacadeError extends Error {
  /** Numeric code from the wasm handle, or `null` when the module could not be used. */
  readonly code: FscpV2FacadeErrorCode | null;

  constructor(message: string, code: FscpV2FacadeErrorCode | null) {
    super(message);
    this.name = "FscpV2FacadeError";
    this.code = code;
  }
}

/**
 * Device-material request for {@link FscpV2Facade.ensureMaterial}, mirroring `WebV2MaterialSpec`.
 *
 * Closed camelCase object: exactly these five fields cross the boundary.
 */
export type FscpV2MaterialSpec = Readonly<{
  /** Owner account id; must be the store's owner. */
  ownerUserUuid: string;
  /** Device the material belongs to. */
  deviceUuid: string;
  /** Key epoch this device signs for. */
  keyEpochId: string;
  /** `signedPreKeyId`. */
  signedPreKeyId: string;
  /** `preKeyId` values of the one-time pre-key pool. */
  oneTimePreKeyIds: string[];
}>;

/**
 * Public summary of the stored v2 device material, mirroring `WebV2MaterialState`.
 *
 * Private halves never cross the boundary; `hasMaterial` says the store holds working material for
 * this device and epoch.
 */
export type FscpV2MaterialState = Readonly<{
  ownerUserUuid: string;
  deviceUuid: string;
  keyEpochId: string;
  deviceKeyId: string;
  hasMaterial: boolean;
}>;

/**
 * One PQXDH handshake block, mirroring `WebV2Handshake`.
 *
 * Closed camelCase object; `recipientOneTimePreKeyId` is `null` for the signed-pre-key fallback.
 */
export type FscpV2Handshake = Readonly<{
  /** Recipient `deviceKeyId` the handshake is addressed to. */
  recipientDeviceKeyId: string;
  /** Recipient signed pre-key used by the PQXDH transcript. */
  recipientSignedPreKeyId: string;
  /** Recipient one-time pre-key, or `null` for the signed-pre-key fallback. */
  recipientOneTimePreKeyId: string | null;
  /** Initiator ephemeral X25519 public key (base64url). */
  ephemeralPublicKeyBase64Url: string;
  /** ML-KEM-768 ciphertext (base64url). */
  mlKemCiphertextBase64Url: string;
}>;

/** One device as the §7.8 recipient policy sees it, mirroring `WebV2DeviceRef`. */
export type FscpV2DeviceRef = Readonly<{
  /** Owning user. */
  userUuid: string;
  /** Device id. */
  deviceUuid: string;
  /** `deviceKeyId` of the device in its own epoch. */
  deviceKeyId: string;
}>;

/**
 * One recipient of an outbound DM, mirroring `WebV2SendRecipient`.
 *
 * `handshake` is present only on the first message of an unacknowledged session; omitted or
 * `null` means the session is already established.
 */
export type FscpV2SendRecipient = Readonly<{
  userUuid: string;
  deviceUuid: string;
  /** `deviceKeyId` of the recipient device in its own epoch. */
  recipientDeviceKeyId: string;
  /** `sessionId` (base64url) of the directed session to advance. */
  sessionId: string;
  /** Handshake of the first message of an unacknowledged session, else `null`. */
  handshake?: FscpV2Handshake | null;
}>;

/** Everything the host hands over to send one DM, mirroring `WebV2SendRequest`. */
export type FscpV2SendRequest = Readonly<{
  /** DM `conversationUuid`; the kernel re-derives and checks it. */
  conversationUuid: string;
  /** Sender's primary epoch (`keyEpochId` of the envelope). */
  keyEpochId: string;
  messageUuid: string;
  messageKeyId: string;
  senderUserUuid: string;
  /** Sender device that owns the sessions. */
  senderDeviceUuid: string;
  /** `YYYY-MM-DDTHH:MM:SS.sssZ`. */
  createdAt: string;
  /** Compact plaintext JSON object (§6.2). */
  plaintext: Record<string, unknown>;
  /** Recipient entries, one per directed session to advance. */
  recipients: FscpV2SendRecipient[];
  /** Active-bundle copy; required exactly when a handshake is present. */
  senderDeviceKeyBundle?: Record<string, unknown> | null;
  /** Base64url frank tag or `null`. */
  frankTagBase64Url?: string | null;
  /** Active devices of the sender in the envelope epoch. */
  senderDevices: FscpV2DeviceRef[];
  /** Active devices of the receiver in their current primary epoch. */
  receiverDevices: FscpV2DeviceRef[];
  /** Active sender devices outside the envelope epoch (must be empty). */
  senderOtherEpochDevices: FscpV2DeviceRef[];
}>;

/** Registry status of the sender device, mirroring `WebV2SenderDeviceStatus`. */
export type FscpV2SenderDeviceStatus = "active" | "pending" | "revoked" | "unknown";

/** Everything the responder needs to answer one handshake, mirroring `WebV2InboundRequest`. */
export type FscpV2InboundRequest = Readonly<{
  /** Sender user from the verified sender bundle. */
  senderUserUuid: string;
  /** Sender device from the verified sender bundle. */
  senderDeviceUuid: string;
  /** Sender key epoch (`initiatorKeyEpochId`). */
  senderKeyEpochId: string;
  /** `identityDhPublicKey` of the verified sender bundle (base64url). */
  senderIdentityDhPublicKeyBase64Url: string;
  /** Handshake as received on the first `fscp2:` wire. */
  handshake: FscpV2Handshake;
  /** `handshake.sessionIdBase64Url` as received. */
  receivedSessionId: string;
  /** First `ratchetHeader.dhPublic` of the initiator (base64url). */
  initiatorRatchetDhPublicKeyBase64Url: string;
}>;

/**
 * Everything the host hands over to gate, verify and decrypt one DM.
 *
 * Mirrors `WebV2ReceiveRequest`: the wire, the verified sender ref, its registry verdict and the
 * local acceptance time.
 */
export type FscpV2ReceiveRequest = Readonly<{
  /** Exact `fscp2:` wire received from the transport. */
  wire: string;
  /** Sender user from the verified sender bundle. */
  senderUserUuid: string;
  /** Sender device from the verified sender bundle. */
  senderDeviceUuid: string;
  /** Registry status of the sender device. */
  senderDeviceStatus: FscpV2SenderDeviceStatus;
  /** Whether the sender epoch is its current primary epoch. */
  senderEpochCurrent: boolean;
  /** Whether the sender `bundleRevision` is stored or inside the retained window. */
  senderBundleRevisionRetained: boolean;
  /** Local acceptance time recorded on the stored replay result. */
  receivedAtUnixSeconds: number;
}>;

/** Verdict of one inbound DM, mirroring `WebV2ReceiveOutcomeKind` wire names. */
export type FscpV2ReceiveOutcomeKind = "opened" | "stored" | "dropped";

/** Result of one inbound DM, mirroring `WebV2ReceiveOutcome`. */
export type FscpV2ReceiveOutcome = Readonly<{
  /** Verdict of the kernel replay gate. */
  outcome: FscpV2ReceiveOutcomeKind;
  /** Decrypted compact JSON for `opened` and `stored`; `null` for `dropped`. */
  plaintextJson: string | null;
}>;

/** Outcome of one upload attempt for a persisted wire, mirroring `WebV2SendAttemptOutcome`. */
export type FscpV2SendAttemptOutcome =
  | "acked"
  | "transportFailure"
  | "recipientsIncomplete"
  | "messageUuidConflict"
  | "rejected";

/**
 * What the upload layer does with a persisted send, mirroring `WebV2SendRetryAction`.
 *
 * Closed discriminated union: `wire` is present only for `retryPersistedWire`, `newMessageUuid`
 * only for `rebuild`, and `code` only for `fail`. The decision itself is the kernel's; this type
 * only names it.
 */
export type FscpV2SendRetryAction =
  | { action: "clearStored"; messageUuid: string; newMessageUuid: null; wire: null; code: null }
  | {
      action: "retryPersistedWire";
      messageUuid: string;
      newMessageUuid: null;
      wire: string;
      code: null;
    }
  | {
      action: "rebuild";
      messageUuid: string;
      newMessageUuid: string;
      wire: null;
      code: null;
    }
  | { action: "fail"; messageUuid: string; newMessageUuid: null; wire: null; code: string };

/** Established outbound session, mirroring the `{ sessionId, handshake }` answer. */
export type FscpV2Established = Readonly<{
  /** `sessionId` the send recipient names. */
  sessionId: string;
  /** Block the first wire must announce. */
  handshake: FscpV2Handshake;
}>;

/** Typed session surface: durability, persistence, device material, establishment and DM I/O. */
export type FscpV2Facade = {
  /** Whether the handle is durable ({@link initFscpV2}) rather than realm-local ({@link newFscpV2}). */
  isDurable(): boolean;
  /** Seal the current state and write it at the next revision (durable handles only). */
  persist(): Promise<void>;
  /** Generate the device material from `spec`, or return the stored ids unchanged. */
  ensureMaterial(spec: FscpV2MaterialSpec): FscpV2MaterialState;
  /**
   * The §3.3 envelope copy of the stored active bundle (empty `oneTimePreKeys`, both signatures
   * re-signed), ready as `senderDeviceKeyBundle`.
   */
  deviceBundle(): Record<string, unknown>;
  /**
   * Establish the initiator side against `bundle`; `oneTimePreKeyId` selects the recipient
   * one-time pre-key (`null` for the signed-pre-key fallback).
   */
  establishOutbound(
    bundle: Record<string, unknown>,
    oneTimePreKeyId?: string | null,
  ): Promise<FscpV2Established>;
  /** Answer one handshake and return the stored `sessionId`. */
  establishInbound(request: FscpV2InboundRequest): Promise<string>;
  /** Build, sign and persist one DM; returns the exact `fscp2:` wire. */
  sendDm(request: FscpV2SendRequest): Promise<string>;
  /** Gate, verify and decrypt one DM. */
  receiveDm(request: FscpV2ReceiveRequest): Promise<FscpV2ReceiveOutcome>;
  /**
   * Decide what the upload layer does with the persisted wire of `messageUuid` and, for a
   * transport failure, return the exact stored bytes to resend unchanged.
   */
  retryPendingSend(
    messageUuid: string,
    outcome: FscpV2SendAttemptOutcome,
    regeneratedMessageUuid: string,
  ): Promise<FscpV2SendRetryAction>;
  /** Release the wasm handle. */
  free(): void;
};

/** Options of {@link initFscpV2}. */
export type InitFscpV2Options = {
  /** Owner account id the handle is bound to. */
  ownerUserUuid: string;
  /** Origin namespace of the sealed `fscp.v2` envelope to open. */
  profileId: string;
};

const V2_HANDLE_MISSING =
  "flora-client-web: the FSCP artifact was built without the `fcs2` feature; " +
  "rebuild it with `--features fscp,fcs2`";

/** Run a synchronous wasm call and normalize its failure. */
function guarded<T>(call: () => T): T {
  try {
    return call();
  } catch (error) {
    throw toFacadeError(error);
  }
}

/** Run an asynchronous wasm call and normalize its failure. */
async function guardedAsync<T>(call: () => Promise<T>): Promise<T> {
  try {
    return await call();
  } catch (error) {
    throw toFacadeError(error);
  }
}

/** Convert a thrown wasm value into a {@link FscpV2FacadeError}. */
function toFacadeError(error: unknown): FscpV2FacadeError {
  if (error instanceof FscpV2FacadeError) return error;
  if (typeof error === "number" && Number.isInteger(error) && error > 0) {
    return new FscpV2FacadeError(
      `FSCP v2 facade failed (code ${error})`,
      error as FscpV2FacadeErrorCode,
    );
  }
  const message = error instanceof Error ? error.message : "FSCP v2 facade call failed";
  return new FscpV2FacadeError(message, null);
}

/** Return the `fcs2` handle class, or fail with a typed null-code error when it is absent. */
function requireV2Handle(glue: FscpWasmGlue): NonNullable<FscpWasmGlue["FscpV2Handle"]> {
  const handle = glue.FscpV2Handle;
  if (!handle) {
    throw new FscpV2FacadeError(V2_HANDLE_MISSING, null);
  }
  return handle;
}

/** Serialize exactly the five closed camelCase fields of the material spec. */
function serializeMaterialSpec(spec: FscpV2MaterialSpec): string {
  return JSON.stringify({
    ownerUserUuid: spec.ownerUserUuid,
    deviceUuid: spec.deviceUuid,
    keyEpochId: spec.keyEpochId,
    signedPreKeyId: spec.signedPreKeyId,
    oneTimePreKeyIds: spec.oneTimePreKeyIds,
  });
}

/** Parse the closed material state, rejecting a non-object or a missing/mistyped field. */
function parseMaterialState(raw: string): FscpV2MaterialState {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new FscpV2FacadeError(
      "FSCP v2 facade returned non-JSON material state",
      FSCP_V2_FACADE_ERROR_CODES.malformed,
    );
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FscpV2FacadeError(
      "FSCP v2 facade returned a non-object material state",
      FSCP_V2_FACADE_ERROR_CODES.malformed,
    );
  }
  const record = value as Record<string, unknown>;
  if (
    typeof record.ownerUserUuid !== "string" ||
    typeof record.deviceUuid !== "string" ||
    typeof record.keyEpochId !== "string" ||
    typeof record.deviceKeyId !== "string" ||
    typeof record.hasMaterial !== "boolean"
  ) {
    throw new FscpV2FacadeError(
      "FSCP v2 facade returned a malformed material state",
      FSCP_V2_FACADE_ERROR_CODES.malformed,
    );
  }
  return {
    ownerUserUuid: record.ownerUserUuid,
    deviceUuid: record.deviceUuid,
    keyEpochId: record.keyEpochId,
    deviceKeyId: record.deviceKeyId,
    hasMaterial: record.hasMaterial,
  };
}

/** Fail an answer that is not the closed object expected, with the frozen `malformed` code. */
function malformedAnswer(detail: string): FscpV2FacadeError {
  return new FscpV2FacadeError(
    `FSCP v2 facade returned a malformed ${detail}`,
    FSCP_V2_FACADE_ERROR_CODES.malformed,
  );
}

/** Parse an answer string into a JSON object, rejecting non-JSON and non-objects. */
function parseJsonObject(raw: string, what: string): Record<string, unknown> {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new FscpV2FacadeError(
      `FSCP v2 facade returned non-JSON ${what}`,
      FSCP_V2_FACADE_ERROR_CODES.malformed,
    );
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw malformedAnswer(what);
  }
  return value as Record<string, unknown>;
}

/** Parse the §3.3 envelope-copy bundle answer into its raw JSON object. */
function parseDeviceBundle(raw: string): Record<string, unknown> {
  return parseJsonObject(raw, "device bundle");
}

/** Serialize the five closed camelCase handshake fields; an absent optional is null. */
function serializeHandshake(handshake: FscpV2Handshake): Record<string, unknown> {
  return {
    recipientDeviceKeyId: handshake.recipientDeviceKeyId,
    recipientSignedPreKeyId: handshake.recipientSignedPreKeyId,
    recipientOneTimePreKeyId: handshake.recipientOneTimePreKeyId ?? null,
    ephemeralPublicKeyBase64Url: handshake.ephemeralPublicKeyBase64Url,
    mlKemCiphertextBase64Url: handshake.mlKemCiphertextBase64Url,
  };
}

/** Serialize exactly the three closed camelCase fields of a device ref. */
function serializeDeviceRef(ref: FscpV2DeviceRef): Record<string, unknown> {
  return {
    userUuid: ref.userUuid,
    deviceUuid: ref.deviceUuid,
    deviceKeyId: ref.deviceKeyId,
  };
}

/** Serialize one recipient; an absent handshake crosses the boundary as null. */
function serializeSendRecipient(recipient: FscpV2SendRecipient): Record<string, unknown> {
  return {
    userUuid: recipient.userUuid,
    deviceUuid: recipient.deviceUuid,
    recipientDeviceKeyId: recipient.recipientDeviceKeyId,
    sessionId: recipient.sessionId,
    handshake: recipient.handshake ? serializeHandshake(recipient.handshake) : null,
  };
}

/** Serialize exactly the fourteen closed camelCase fields of a send request. */
function serializeSendRequest(request: FscpV2SendRequest): string {
  return JSON.stringify({
    conversationUuid: request.conversationUuid,
    keyEpochId: request.keyEpochId,
    messageUuid: request.messageUuid,
    messageKeyId: request.messageKeyId,
    senderUserUuid: request.senderUserUuid,
    senderDeviceUuid: request.senderDeviceUuid,
    createdAt: request.createdAt,
    plaintext: request.plaintext,
    recipients: request.recipients.map(serializeSendRecipient),
    senderDeviceKeyBundle: request.senderDeviceKeyBundle ?? null,
    frankTagBase64Url: request.frankTagBase64Url ?? null,
    senderDevices: request.senderDevices.map(serializeDeviceRef),
    receiverDevices: request.receiverDevices.map(serializeDeviceRef),
    senderOtherEpochDevices: request.senderOtherEpochDevices.map(serializeDeviceRef),
  });
}

/** Serialize exactly the seven closed camelCase fields of an inbound request. */
function serializeInboundRequest(request: FscpV2InboundRequest): string {
  return JSON.stringify({
    senderUserUuid: request.senderUserUuid,
    senderDeviceUuid: request.senderDeviceUuid,
    senderKeyEpochId: request.senderKeyEpochId,
    senderIdentityDhPublicKeyBase64Url: request.senderIdentityDhPublicKeyBase64Url,
    handshake: serializeHandshake(request.handshake),
    receivedSessionId: request.receivedSessionId,
    initiatorRatchetDhPublicKeyBase64Url: request.initiatorRatchetDhPublicKeyBase64Url,
  });
}

/** Serialize exactly the seven closed camelCase fields of a receive request. */
function serializeReceiveRequest(request: FscpV2ReceiveRequest): string {
  return JSON.stringify({
    wire: request.wire,
    senderUserUuid: request.senderUserUuid,
    senderDeviceUuid: request.senderDeviceUuid,
    senderDeviceStatus: request.senderDeviceStatus,
    senderEpochCurrent: request.senderEpochCurrent,
    senderBundleRevisionRetained: request.senderBundleRevisionRetained,
    receivedAtUnixSeconds: request.receivedAtUnixSeconds,
  });
}

/** Parse one handshake block, rejecting a missing or mistyped field. */
function parseHandshakeValue(value: unknown): FscpV2Handshake {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw malformedAnswer("handshake");
  }
  const record = value as Record<string, unknown>;
  const oneTimePreKeyId = record.recipientOneTimePreKeyId;
  if (
    typeof record.recipientDeviceKeyId !== "string" ||
    typeof record.recipientSignedPreKeyId !== "string" ||
    (oneTimePreKeyId !== null && typeof oneTimePreKeyId !== "string") ||
    typeof record.ephemeralPublicKeyBase64Url !== "string" ||
    typeof record.mlKemCiphertextBase64Url !== "string"
  ) {
    throw malformedAnswer("handshake");
  }
  return {
    recipientDeviceKeyId: record.recipientDeviceKeyId,
    recipientSignedPreKeyId: record.recipientSignedPreKeyId,
    recipientOneTimePreKeyId: oneTimePreKeyId,
    ephemeralPublicKeyBase64Url: record.ephemeralPublicKeyBase64Url,
    mlKemCiphertextBase64Url: record.mlKemCiphertextBase64Url,
  };
}

/** Parse the `{ sessionId, handshake }` answer of an outbound establishment. */
function parseEstablished(raw: string): FscpV2Established {
  const record = parseJsonObject(raw, "established session");
  if (typeof record.sessionId !== "string") {
    throw malformedAnswer("established session");
  }
  return {
    sessionId: record.sessionId,
    handshake: parseHandshakeValue(record.handshake),
  };
}

/** Parse the `{ outcome, plaintextJson }` answer of one inbound DM. */
function parseReceiveOutcome(raw: string): FscpV2ReceiveOutcome {
  const record = parseJsonObject(raw, "receive outcome");
  const outcome = record.outcome;
  if (outcome !== "opened" && outcome !== "stored" && outcome !== "dropped") {
    throw malformedAnswer("receive outcome");
  }
  const plaintextJson = record.plaintextJson;
  if (plaintextJson !== null && typeof plaintextJson !== "string") {
    throw malformedAnswer("receive outcome");
  }
  return { outcome, plaintextJson };
}

/** Exact closed key set of a retry action; anything else is malformed. */
const SEND_RETRY_ACTION_KEYS = [
  "action",
  "messageUuid",
  "newMessageUuid",
  "wire",
  "code",
] as const;

/**
 * Parse the closed retry-action answer, rejecting an unknown/extra/missing key, a value of the
 * wrong JSON type, a retry without a wire, a rebuild without `newMessageUuid`, and a fail without
 * a `code`.
 */
function parseSendRetryAction(raw: string): FscpV2SendRetryAction {
  const record = parseJsonObject(raw, "send retry action");
  const keys = Object.keys(record);
  const closed =
    keys.length === SEND_RETRY_ACTION_KEYS.length &&
    SEND_RETRY_ACTION_KEYS.every((key) => keys.includes(key));
  if (!closed) {
    throw malformedAnswer("send retry action");
  }
  const { action, messageUuid, newMessageUuid, wire, code } = record;
  if (typeof messageUuid !== "string") {
    throw malformedAnswer("send retry action");
  }
  switch (action) {
    case "clearStored":
      if (newMessageUuid !== null || wire !== null || code !== null) {
        throw malformedAnswer("send retry action");
      }
      return { action, messageUuid, newMessageUuid: null, wire: null, code: null };
    case "retryPersistedWire":
      if (newMessageUuid !== null || typeof wire !== "string" || code !== null) {
        throw malformedAnswer("send retry action");
      }
      return { action, messageUuid, newMessageUuid: null, wire, code: null };
    case "rebuild":
      if (typeof newMessageUuid !== "string" || wire !== null || code !== null) {
        throw malformedAnswer("send retry action");
      }
      return { action, messageUuid, newMessageUuid, wire: null, code: null };
    case "fail":
      if (newMessageUuid !== null || wire !== null || typeof code !== "string") {
        throw malformedAnswer("send retry action");
      }
      return { action, messageUuid, newMessageUuid: null, wire: null, code };
    default:
      throw malformedAnswer("send retry action");
  }
}

/** Bridge the raw handle to the typed session surface. */
function createFacade(raw: FscpWasmV2Handle): FscpV2Facade {
  return {
    isDurable: () => guarded(() => raw.is_durable()),
    persist: () => guardedAsync(() => raw.persist()),
    ensureMaterial: (spec) =>
      guarded(() => parseMaterialState(raw.ensure_material(serializeMaterialSpec(spec)))),
    deviceBundle: () => guarded(() => parseDeviceBundle(raw.device_bundle())),
    establishOutbound: (bundle, oneTimePreKeyId) =>
      guardedAsync(async () =>
        parseEstablished(
          await raw.establish_outbound(JSON.stringify(bundle), oneTimePreKeyId ?? null),
        ),
      ),
    establishInbound: (request) =>
      guardedAsync(() => raw.establish_inbound(serializeInboundRequest(request))),
    sendDm: (request) => guardedAsync(() => raw.send_dm(serializeSendRequest(request))),
    receiveDm: (request) =>
      guardedAsync(async () => {
        const answer = await raw.receive_dm(serializeReceiveRequest(request));
        return parseReceiveOutcome(answer);
      }),
    retryPendingSend: (messageUuid, outcome, regeneratedMessageUuid) =>
      guardedAsync(async () =>
        parseSendRetryAction(
          await raw.retry_pending_send(messageUuid, outcome, regeneratedMessageUuid),
        ),
      ),
    free: () => guarded(() => raw.free()),
  };
}

/**
 * Open a realm-local handle for `ownerUserUuid` (`new`); a reload starts empty.
 *
 * Throws {@link FscpV2FacadeError} with `code: null` when the loaded artifact has no `FscpV2Handle`
 * class (built without `fcs2`).
 */
export function newFscpV2(glue: FscpWasmGlue, ownerUserUuid: string): FscpV2Facade {
  const Handle = requireV2Handle(glue);
  return createFacade(guarded(() => new Handle(ownerUserUuid)));
}

/**
 * Open the durable handle of `options.ownerUserUuid`/`options.profileId` (`open`).
 *
 * Throws {@link FscpV2FacadeError} with `code: null` when the loaded artifact has no
 * `FscpV2Handle` class (built without `fcs2`); a sealed-envelope failure carries the `store` code.
 */
export async function initFscpV2(
  glue: FscpWasmGlue,
  options: InitFscpV2Options,
): Promise<FscpV2Facade> {
  const Handle = requireV2Handle(glue);
  const raw = await guardedAsync(() => Handle.open(options.profileId, options.ownerUserUuid));
  return createFacade(raw);
}
