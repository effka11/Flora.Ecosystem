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
 * Durability, persistence, device material, outbound/inbound PQXDH establishment, one DM send,
 * one DM receive, the first-epoch `POST .../epochs` bootstrap, device approval and device-to-device
 * recovery preparation/send. Every request and answer is a closed camelCase object mirroring the
 * Rust `WebV2*` structs; this module only serializes requests and parses answers. v2 groups,
 * backups and organizer state stay outside this wrapper.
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

import {
  FSCP_DECRYPT_ERROR_TEXT,
  installFscpTransport,
  type FscpTransportHandler,
  type FscpWasmGlue,
  type FscpWasmV2Handle,
} from "./wasm.js";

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
  /** The first-epoch bootstrap was refused or failed (`WebFscpV2FacadeErrorCode::Bootstrap`). */
  bootstrap: 10,
  /** The sender bundle rebinds a different account identity than the stored anchor (D54). */
  senderIdentityRebind: 11,
  /** The active-device approval failed (`WebFscpV2FacadeErrorCode::Approve`). */
  approve: 12,
  /** The device-to-device recovery preparation or send failed (`WebFscpV2FacadeErrorCode::D2d`). */
  d2d: 13,
  /** A password-based key backup restore or passphrase rotation failed. */
  backup: 14,
  /** A transient store/platform failure (IndexedDB or WebCrypto unavailable): keep the stored document. */
  storeUnavailable: 15,
  /** The wire names another sender than the sender pair the receive request pinned. */
  senderMismatch: 16,
} as const);

/** Union of the known stable v2 codes; a newer wasm build may report a number outside it. */
export type FscpV2FacadeErrorCode =
  (typeof FSCP_V2_FACADE_ERROR_CODES)[keyof typeof FSCP_V2_FACADE_ERROR_CODES];

/**
 * v2 codes that are a decrypt-class failure (`fscp_v2.md` §16).
 *
 * `receive` is the gated read path and `crypto` is a primitive failure inside it; both end at the
 * canonical decrypt text. Every other code — build, store, session, material, bundle and the D54
 * `senderIdentityRebind` — keeps its typed flow and is absent.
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
 * Mirrors `WebV2ReceiveRequest`: the wire, the expected sender pair, its registry verdict and the
 * local acceptance time. The sender pair is a pin: the wire must name the same
 * `senderUserUuid`/`senderDeviceUuid` or the receive fails with `senderMismatch`.
 */
export type FscpV2ReceiveRequest = Readonly<{
  /** Exact `fscp2:` wire received from the transport. */
  wire: string;
  /** Expected sender user: the wire must name the same sender. */
  senderUserUuid: string;
  /** Expected sender device: the wire must name the same device. */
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

/**
 * Result of one checked inbound DM, mirroring `WebV2CheckedReceiveOutcome` (D54).
 *
 * `identity` is the binding verdict of the envelope's sender bundle: `bound` when it matches the
 * stored anchor, `firstContact` when no anchor exists yet, `null` for a replay or a bundle-less
 * message. The three flags are the store actions the verdict demands; `firstContact` warns once
 * (`keyChangeWarning`) and never resets, while `bound`/`null` set all three flags false. A rebind
 * is a `senderIdentityRebind` failure, not an outcome.
 */
export type FscpV2CheckedReceiveOutcome = Readonly<{
  /** Verdict of the kernel replay gate. */
  outcome: FscpV2ReceiveOutcomeKind;
  /** Decrypted compact JSON for `opened` and `stored`; `null` for `dropped`. */
  plaintextJson: string | null;
  /** Binding verdict of the sender bundle; `null` when the check did not run. */
  identity: "bound" | "firstContact" | null;
  /** Whether the UI must warn about a first contact; false for every other verdict. */
  keyChangeWarning: boolean;
  /** Whether the host must drop verified state; false in this contract. */
  resetVerifiedState: boolean;
  /** Whether the host must drop the stored safety number; false in this contract. */
  resetSafetyNumber: boolean;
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

/** Account FSM state the bootstrap request names (`fscp_v2.md` §3.5/§3.6, D18/D32). */
export type FscpV2BootstrapAccountState =
  | "notInitialized"
  | "locked"
  | "activeNewEpoch"
  | "active";

/**
 * Closed camelCase input of {@link FscpV2Facade.bootstrapEpoch}, mirroring
 * `WebV2BootstrapRequestV2`.
 *
 * Exactly these fifteen fields cross the boundary. `accountRecoverySessionId` and `stepUpToken`
 * accept `null` or absence; the serializer emits `null` for both so Rust always sees the key.
 * Rust validates ids, the one-time pre-key pool and the salt/nonce lengths.
 */
export type FscpV2BootstrapRequest = Readonly<{
  /** Current account FSM state. */
  accountState: FscpV2BootstrapAccountState;
  /** New primary epoch. */
  newKeyEpochId: string;
  /** Caller-generated idempotency key; retries reuse it. */
  idempotencyKey: string;
  /** Explicit UI confirmation of the data-loss message (§3.5). */
  uxConfirmationId: string;
  /** Fresh account-recovery session for `locked`/`activeNewEpoch`; `null` when not required. */
  accountRecoverySessionId?: string | null;
  /** Fresh step-up token for `active`; `null` when not required. */
  stepUpToken?: string | null;
  /** Genesis device of the new epoch. */
  deviceUuid: string;
  /** Signed pre-key id of the genesis device. */
  signedPreKeyId: string;
  /** One-time pre-key ids of the genesis device, in the order given. */
  oneTimePreKeyIds: string[];
  /** Backup passphrase (the account password on Flora). */
  passphrase: string;
  /** 16-byte Argon2id salt of the first-epoch backup. */
  saltBase64Url: string;
  /** 24-byte XChaCha20-Poly1305 nonce of the first-epoch backup. */
  nonceBase64Url: string;
  /** `backupKeyId` of the new record. */
  backupKeyId: string;
  /** `createdAt` of the new record. */
  createdAt: string;
  /** `updatedAt` of this write. */
  updatedAt: string;
}>;

/** Wire names of the §16 epoch-rotation refusals (`EpochRotationRejectV2`). */
export type FscpV2BootstrapRejectCode =
  | "notAllowed"
  | "stepUpRequired"
  | "revisionConflict"
  | "epochMismatch"
  | "identityConflict"
  | "unsupportedVersion"
  | "kdfNotAllowed"
  | "unknown";

/** Closed outcome of {@link FscpV2Facade.bootstrapEpoch}. */
export type FscpV2BootstrapOutcome =
  | Readonly<{ status: "bootstrapped"; newKeyEpochId: string }>
  | Readonly<{ status: "rejected"; code: FscpV2BootstrapRejectCode }>;

/**
 * Plaintext the sending device persisted for one of its own messages.
 *
 * §6.3: the sender is not a recipient of its own send, so its `bodyKey` never comes back in the
 * wire and `receiveDm` cannot open its own message after a reload. The store keeps the local copy;
 * `wirePrefix` stays internal to the store and is not part of this projection.
 */
export type FscpV2OwnPlaintext = Readonly<{
  /** Message the plaintext belongs to. */
  messageUuid: string;
  /** Conversation the message was sent to. */
  conversationUuid: string;
  /** RFC3339 UTC send time recorded with the copy. */
  createdAt: string;
  /** Local plaintext object as the sender sealed it (display fields included). */
  plaintext: Record<string, unknown>;
}>;

/**
 * Input of {@link FscpV2Facade.approveDevice}, mirroring `FscpV2ApproveDeviceRequest`.
 *
 * Closed camelCase object: exactly these seven fields cross the boundary.
 */
export type FscpV2ApproveDeviceRequest = Readonly<{
  /** Owner account id. */
  userUuid: string;
  /** Primary epoch the approving device signs in. */
  keyEpochId: string;
  /** Registry status of the approving device. */
  approverStatus: "active" | "pending" | "revoked";
  /** Device being approved. */
  newDeviceUuid: string;
  /** `deviceKeyId` of the new device. */
  newDeviceKeyId: string;
  /** Ed25519 signing public key of the new device (base64url). */
  newDeviceSigningEd25519PublicKeyBase64Url: string;
  /** ML-DSA-65 signing public key of the new device (base64url). */
  newDeviceSigningMlDsa65PublicKeyBase64Url: string;
}>;

/**
 * Answer of {@link FscpV2Facade.approveDevice}, mirroring `FscpV2ApproveDeviceRequestDto`.
 *
 * Closed camelCase object: exactly these six string fields cross the boundary.
 */
export type FscpV2ApproveDeviceRequestDto = Readonly<{
  /** Approving device that produced the signatures. */
  approvingDeviceUuid: string;
  /** `deviceKeyId` of the new device. */
  newDeviceKeyId: string;
  /** Ed25519 signing public key of the new device (base64url). */
  newDeviceSigningEd25519PublicKeyBase64Url: string;
  /** ML-DSA-65 signing public key of the new device (base64url). */
  newDeviceSigningMlDsa65PublicKeyBase64Url: string;
  /** Ed25519 approval signature (base64url). */
  approvalSignatureBase64Url: string;
  /** ML-DSA-65 approval signature (base64url). */
  approvalMlDsa65SignatureBase64Url: string;
}>;

/** Answer of {@link FscpV2Facade.signDeviceProof}, mirroring `WebV2DeviceRequestProof`. */
export type FscpV2DeviceRequestProof = Readonly<{
  /** Device that signed the proof. */
  deviceUuid: string;
  /** UTC Unix timestamp in seconds covered by the signature. */
  timestampUnixSeconds: number;
  /** Base64url (no padding) of the 16-byte nonce. */
  nonceBase64Url: string;
  /** Ed25519 half of the hybrid signature (base64url). */
  ed25519SignatureBase64Url: string;
  /** ML-DSA-65 half of the hybrid signature (base64url). */
  mlDsa65SignatureBase64Url: string;
}>;

/**
 * Input of {@link FscpV2Facade.prepareD2dTarget}, mirroring `FscpV2D2dTargetRequest`.
 *
 * Closed camelCase object: exactly these nine fields cross the boundary; the nullable fields are
 * emitted as explicit `null`.
 */
export type FscpV2D2dTargetRequest = Readonly<{
  /** Owner account id. */
  userUuid: string;
  /** Primary epoch the recovery runs in. */
  keyEpochId: string;
  /** Device receiving the recovered material. */
  targetDeviceUuid: string;
  /** `deviceKeyId` of the target device. */
  targetDeviceKeyId: string;
  /** Target device bundle object. */
  targetBundle: Record<string, unknown>;
  /** Registry status of the target device. */
  targetStatus: "pending" | "active" | "revoked";
  /** Stored approve record of the target device, or `null` when none exists. */
  approveRecord: Record<string, unknown> | null;
  /** Approving device bundle object, or `null` when none exists. */
  approverBundle: Record<string, unknown> | null;
  /** Registry status of the approving device, or `null` when there is none. */
  approverStatus: "pending" | "active" | "revoked" | null;
}>;

/** Answer of {@link FscpV2Facade.prepareD2dTarget}, mirroring `FscpV2D2dTargetPrepared`. */
export type FscpV2D2dTargetPrepared = Readonly<{
  /** Device the prepared bundle belongs to. */
  deviceUuid: string;
  /** `deviceKeyId` of the prepared device. */
  deviceKeyId: string;
  /** Fingerprint of the prepared target bundle (hex). */
  fingerprintHex: string;
}>;

/**
 * Input of {@link FscpV2Facade.sendD2dRecovery}, mirroring `FscpV2D2dSendRequest`.
 *
 * The nine target fields plus the recovery request id, confirmation hex and nullable trusted-device
 * approval token; the serializer emits all twelve camelCase keys.
 */
export type FscpV2D2dSendRequest = Readonly<
  FscpV2D2dTargetRequest & {
    /** Recovery request id this send answers. */
    recoveryRequestId: string;
    /** Confirmation hex of the recovery attempt. */
    confirmationHex: string;
    /** Trusted-device approval token, or `null` when the attempt carries none. */
    trustedDeviceApprovalToken: string | null;
  }
>;

/**
 * Input of {@link FscpV2Facade.applyD2dEnvelope}, mirroring `WebV2ApplyD2dRequest`.
 *
 * Closed camelCase object: the stored envelope and verified source bundle plus the server
 * expiry and current Unix seconds for the local fail-closed TTL check.
 */
export type FscpV2ApplyD2dRequest = Readonly<{
  /** Recovery request this envelope answers. */
  recoveryRequestId: string;
  /** Active source device that sealed the envelope. */
  sourceDeviceUuid: string;
  /** Server expiry of the stored envelope as Unix seconds. */
  expiresAtUnixSeconds: number;
  /** Current time as Unix seconds. */
  nowUnixSeconds: number;
  /** Stored `DeviceToDeviceRecoveryEnvelopeV2` object. */
  envelope: Record<string, unknown>;
  /** Verified public active bundle of the source device. */
  sourceBundle: Record<string, unknown>;
}>;

/** Answer of {@link FscpV2Facade.applyD2dEnvelope}, mirroring `WebV2D2dApplied`. */
export type FscpV2D2dApplied = Readonly<{
  /** Recovery request the applied envelope carried. */
  recoveryRequestId: string;
  /** Number of epochs whose material was applied. */
  epochsApplied: number;
}>;

/** Input of {@link FscpV2Facade.restoreKeyBackup}. */
export type FscpV2RestoreBackupRequest = Readonly<{
  /** Account password that opens the server key backup. */
  password: string;
  /** Current primary epoch reported by the device registry. */
  primaryKeyEpochId: string;
}>;

/** Answer of {@link FscpV2Facade.restoreKeyBackup}. */
export type FscpV2BackupRestored = Readonly<{
  /** Primary epoch the restored backup belongs to. */
  primaryKeyEpochId: string;
  /** Number of restored key epochs. */
  epochsApplied: number;
}>;

/** Input of {@link FscpV2Facade.rotateKeyBackupPassphrase}. */
export type FscpV2RotateBackupPassphraseRequest = Readonly<{
  /** Current passphrase opening the stored backup. */
  oldPassword: string;
  /** New passphrase sealing the stored backup. */
  newPassword: string;
  /** `updatedAt` of the new outer record (ISO timestamp). */
  updatedAt: string;
}>;

/**
 * Typed session surface: durability, persistence, device material, establishment, DM I/O, the
 * one-time first-epoch bootstrap, device approval and device-to-device recovery.
 */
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
  /** The §3.2 pending bundle of the stored device with its full one-time pre-key pool. */
  pendingDeviceBundle(): Record<string, unknown>;
  /** The §3.2 active bundle of the stored device with its full one-time pre-key pool. */
  activeDeviceBundle(): Record<string, unknown>;
  /** Open and atomically apply one verified §10.4 D2D recovery envelope. */
  applyD2dEnvelope(request: FscpV2ApplyD2dRequest): Promise<FscpV2D2dApplied>;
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
   * Same receive path as {@link receiveDm} plus the D54 sender-identity check; the answer names
   * the binding verdict and the store actions it demands alongside the replay verdict.
   */
  receiveDmChecked(request: FscpV2ReceiveRequest): Promise<FscpV2CheckedReceiveOutcome>;
  /**
   * Read-only preview of one DM: the same checked answer shape, but nothing is persisted — no
   * replay consumption, no session advance and no TOFU identity anchor. The rendered thread must
   * keep using {@link receiveDmChecked}, the single durable accept.
   */
  receiveDmPreview(request: FscpV2ReceiveRequest): Promise<FscpV2CheckedReceiveOutcome>;
  /**
   * Decide what the upload layer does with the persisted wire of `messageUuid` and, for a
   * transport failure, return the exact stored bytes to resend unchanged.
   */
  retryPendingSend(
    messageUuid: string,
    outcome: FscpV2SendAttemptOutcome,
    regeneratedMessageUuid: string,
  ): Promise<FscpV2SendRetryAction>;
  /** Sign the §3.4 approval of a new device with the active approving device (synchronous). */
  approveDevice(request: FscpV2ApproveDeviceRequest): FscpV2ApproveDeviceRequestDto;
  /** Sign one canonical per-request device proof with this device's active signing keys. */
  signDeviceProof(method: string, pathAndQuery: string): FscpV2DeviceRequestProof;
  /** Prepare the D2D target bundle and fingerprint of a recovery attempt. */
  prepareD2dTarget(request: FscpV2D2dTargetRequest): Promise<FscpV2D2dTargetPrepared>;
  /** Send a D2D recovery request; answers the open `DeviceToDeviceRecoveryEnvelopeV2` object. */
  sendD2dRecovery(request: FscpV2D2dSendRequest): Promise<Record<string, unknown>>;
  /** Install the host transport callback the epoch bootstrap exchanges through. */
  setTransport(handler: FscpTransportHandler): void;
  /** Create the first v2 primary epoch (§3.5/§3.6) through the installed transport. */
  bootstrapEpoch(request: FscpV2BootstrapRequest): Promise<FscpV2BootstrapOutcome>;
  /** Drop a persisted bootstrap attempt without touching the local history. */
  discardPendingBootstrap(): Promise<void>;
  /** Open the server key backup with the account password and apply its epochs/sessions. */
  restoreKeyBackup(request: FscpV2RestoreBackupRequest): Promise<FscpV2BackupRestored>;
  /** Re-seal the server key backup under a new passphrase; `null` when no record exists. */
  rotateKeyBackupPassphrase(
    request: FscpV2RotateBackupPassphraseRequest,
  ): Promise<number | null>;
  /** Local plaintext of an own send keyed by its message id, or `null` when the store has none. */
  ownPlaintext(messageUuid: string): Promise<FscpV2OwnPlaintext | null>;
  /** Same lookup keyed by the wire the caller holds, or `null` when the store has none. */
  ownPlaintextForWire(wire: string): Promise<FscpV2OwnPlaintext | null>;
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

/** Fail a request whose fields do not match the closed camelCase shape, with `malformed`. */
function malformedRequest(detail: string): FscpV2FacadeError {
  return new FscpV2FacadeError(
    `FSCP v2 facade rejected a malformed ${detail} request`,
    FSCP_V2_FACADE_ERROR_CODES.malformed,
  );
}

/** True when `value` is a plain JSON object (not null and not an array). */
function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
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

/** Parse the closed `{ recoveryRequestId, epochsApplied }` D2D apply answer. */
function parseBackupRestored(raw: string): FscpV2BackupRestored {
  const record = parseJsonObject(raw, "backup restore answer");
  if (
    !hasClosedKeys(record, ["primaryKeyEpochId", "epochsApplied"]) ||
    typeof record.primaryKeyEpochId !== "string" ||
    typeof record.epochsApplied !== "number" ||
    !Number.isInteger(record.epochsApplied) ||
    record.epochsApplied < 0
  ) {
    throw malformedAnswer("backup restore answer");
  }
  return {
    primaryKeyEpochId: record.primaryKeyEpochId,
    epochsApplied: record.epochsApplied,
  };
}

function parseRotateBackupPassphraseAnswer(raw: string): number | null {
  const record = parseJsonObject(raw, "backup passphrase rotation answer");
  if (!hasClosedKeys(record, ["backupRevision"])) {
    throw malformedAnswer("backup passphrase rotation answer");
  }
  const value = record.backupRevision;
  if (value === null) return null;
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
    throw malformedAnswer("backup passphrase rotation answer");
  }
  return value;
}

function parseD2dApplied(raw: string): FscpV2D2dApplied {
  const record = parseJsonObject(raw, "device-to-device apply answer");
  if (
    !hasClosedKeys(record, ["recoveryRequestId", "epochsApplied"]) ||
    typeof record.recoveryRequestId !== "string" ||
    typeof record.epochsApplied !== "number" ||
    !Number.isInteger(record.epochsApplied) ||
    record.epochsApplied < 0
  ) {
    throw malformedAnswer("device-to-device apply answer");
  }
  return { recoveryRequestId: record.recoveryRequestId, epochsApplied: record.epochsApplied };
}

/** Serialize the six closed camelCase fields of a D2D apply request. */
function serializeApplyD2dRequest(request: FscpV2ApplyD2dRequest): string {
  if (!isPlainObject(request.envelope) || !isPlainObject(request.sourceBundle)) {
    throw malformedRequest("device-to-device apply");
  }
  if (
    !Number.isInteger(request.expiresAtUnixSeconds) ||
    !Number.isInteger(request.nowUnixSeconds)
  ) {
    throw malformedRequest("device-to-device apply time");
  }
  return JSON.stringify({
    recoveryRequestId: request.recoveryRequestId,
    sourceDeviceUuid: request.sourceDeviceUuid,
    expiresAtUnixSeconds: request.expiresAtUnixSeconds,
    nowUnixSeconds: request.nowUnixSeconds,
    envelope: request.envelope,
    sourceBundle: request.sourceBundle,
  });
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

/** Serialize exactly the seven closed camelCase fields of an approve-device request. */
function serializeApproveDeviceRequest(request: FscpV2ApproveDeviceRequest): string {
  return JSON.stringify({
    userUuid: request.userUuid,
    keyEpochId: request.keyEpochId,
    approverStatus: request.approverStatus,
    newDeviceUuid: request.newDeviceUuid,
    newDeviceKeyId: request.newDeviceKeyId,
    newDeviceSigningEd25519PublicKeyBase64Url:
      request.newDeviceSigningEd25519PublicKeyBase64Url,
    newDeviceSigningMlDsa65PublicKeyBase64Url:
      request.newDeviceSigningMlDsa65PublicKeyBase64Url,
  });
}

/**
 * Serialize the nine closed camelCase fields of a D2D target request, validating that the object
 * fields are plain JSON objects (or `null` where nullable) and emitting explicit `null`s.
 */
function serializeD2dTargetFields(request: FscpV2D2dTargetRequest): Record<string, unknown> {
  if (!isPlainObject(request.targetBundle)) {
    throw malformedRequest("device-to-device target bundle");
  }
  if (request.approveRecord !== null && !isPlainObject(request.approveRecord)) {
    throw malformedRequest("device-to-device approve record");
  }
  if (request.approverBundle !== null && !isPlainObject(request.approverBundle)) {
    throw malformedRequest("device-to-device approver bundle");
  }
  return {
    userUuid: request.userUuid,
    keyEpochId: request.keyEpochId,
    targetDeviceUuid: request.targetDeviceUuid,
    targetDeviceKeyId: request.targetDeviceKeyId,
    targetBundle: request.targetBundle,
    targetStatus: request.targetStatus,
    approveRecord: request.approveRecord,
    approverBundle: request.approverBundle,
    approverStatus: request.approverStatus,
  };
}

/** Serialize exactly the nine closed camelCase fields of a D2D target request. */
function serializeD2dTargetRequest(request: FscpV2D2dTargetRequest): string {
  return JSON.stringify(serializeD2dTargetFields(request));
}

/** Serialize exactly the twelve closed camelCase fields of a D2D send request. */
function serializeD2dSendRequest(request: FscpV2D2dSendRequest): string {
  if (
    request.trustedDeviceApprovalToken !== null &&
    typeof request.trustedDeviceApprovalToken !== "string"
  ) {
    throw malformedRequest("device-to-device approval token");
  }
  return JSON.stringify({
    ...serializeD2dTargetFields(request),
    recoveryRequestId: request.recoveryRequestId,
    confirmationHex: request.confirmationHex,
    trustedDeviceApprovalToken: request.trustedDeviceApprovalToken,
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

/** Exact closed key set of a checked receive outcome. */
const CHECKED_RECEIVE_KEYS = [
  "outcome",
  "plaintextJson",
  "identity",
  "keyChangeWarning",
  "resetVerifiedState",
  "resetSafetyNumber",
] as const;

/**
 * Parse the closed checked-receive answer, rejecting a missing/extra key, a value of the wrong
 * JSON type, an unknown identity verdict and a flag set the verdict forbids (D54).
 */
function parseCheckedReceiveOutcome(raw: string): FscpV2CheckedReceiveOutcome {
  const what = "checked receive outcome";
  const record = parseJsonObject(raw, what);
  if (!hasClosedKeys(record, CHECKED_RECEIVE_KEYS)) {
    throw malformedAnswer(what);
  }
  const outcome = record.outcome;
  if (outcome !== "opened" && outcome !== "stored" && outcome !== "dropped") {
    throw malformedAnswer(what);
  }
  const plaintextJson = record.plaintextJson;
  if (plaintextJson !== null && typeof plaintextJson !== "string") {
    throw malformedAnswer(what);
  }
  const identity = record.identity;
  if (identity !== null && identity !== "bound" && identity !== "firstContact") {
    throw malformedAnswer(what);
  }
  const keyChangeWarning = record.keyChangeWarning;
  const resetVerifiedState = record.resetVerifiedState;
  const resetSafetyNumber = record.resetSafetyNumber;
  if (
    typeof keyChangeWarning !== "boolean" ||
    typeof resetVerifiedState !== "boolean" ||
    typeof resetSafetyNumber !== "boolean"
  ) {
    throw malformedAnswer(what);
  }
  if (identity === "firstContact") {
    if (!keyChangeWarning || resetVerifiedState || resetSafetyNumber) {
      throw malformedAnswer(what);
    }
  } else if (keyChangeWarning || resetVerifiedState || resetSafetyNumber) {
    throw malformedAnswer(what);
  }
  return {
    outcome,
    plaintextJson,
    identity,
    keyChangeWarning,
    resetVerifiedState,
    resetSafetyNumber,
  };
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

/** Exact closed reject-code vocabulary of a bootstrap outcome. */
const FSCP_V2_BOOTSTRAP_REJECT_CODES: readonly FscpV2BootstrapRejectCode[] = Object.freeze([
  "notAllowed",
  "stepUpRequired",
  "revisionConflict",
  "epochMismatch",
  "identityConflict",
  "unsupportedVersion",
  "kdfNotAllowed",
  "unknown",
]);

/** Exact closed key set of a bootstrapped outcome. */
const BOOTSTRAP_BOOTSTRAPPED_KEYS = ["status", "newKeyEpochId"] as const;

/** Exact closed key set of a rejected outcome. */
const BOOTSTRAP_REJECTED_KEYS = ["status", "code"] as const;

/** True when `record` carries exactly the keys of `expected`. */
function hasClosedKeys(record: Record<string, unknown>, expected: readonly string[]): boolean {
  const keys = Object.keys(record);
  return keys.length === expected.length && expected.every((key) => keys.includes(key));
}

/** Serialize exactly the fifteen closed camelCase fields; an absent optional is null. */
function serializeBootstrapRequest(request: FscpV2BootstrapRequest): string {
  return JSON.stringify({
    accountState: request.accountState,
    newKeyEpochId: request.newKeyEpochId,
    idempotencyKey: request.idempotencyKey,
    uxConfirmationId: request.uxConfirmationId,
    accountRecoverySessionId: request.accountRecoverySessionId ?? null,
    stepUpToken: request.stepUpToken ?? null,
    deviceUuid: request.deviceUuid,
    signedPreKeyId: request.signedPreKeyId,
    oneTimePreKeyIds: [...request.oneTimePreKeyIds],
    passphrase: request.passphrase,
    saltBase64Url: request.saltBase64Url,
    nonceBase64Url: request.nonceBase64Url,
    backupKeyId: request.backupKeyId,
    createdAt: request.createdAt,
    updatedAt: request.updatedAt,
  });
}

/**
 * Parse the closed bootstrap outcome, rejecting a non-object, a missing/extra key, a value of the
 * wrong JSON type, an unknown status or reject code, a bootstrapped answer carrying `code` and a
 * rejected answer carrying `newKeyEpochId`.
 */
function parseBootstrapOutcome(raw: string): FscpV2BootstrapOutcome {
  const what = "bootstrap outcome";
  const record = parseJsonObject(raw, what);
  if (record.status === "bootstrapped") {
    if (
      !hasClosedKeys(record, BOOTSTRAP_BOOTSTRAPPED_KEYS) ||
      typeof record.newKeyEpochId !== "string"
    ) {
      throw malformedAnswer(what);
    }
    return { status: "bootstrapped", newKeyEpochId: record.newKeyEpochId };
  }
  if (record.status === "rejected") {
    if (!hasClosedKeys(record, BOOTSTRAP_REJECTED_KEYS) || typeof record.code !== "string") {
      throw malformedAnswer(what);
    }
    if (!(FSCP_V2_BOOTSTRAP_REJECT_CODES as readonly string[]).includes(record.code)) {
      throw malformedAnswer(what);
    }
    return { status: "rejected", code: record.code as FscpV2BootstrapRejectCode };
  }
  throw malformedAnswer(what);
}

/** Exact closed key set of a persisted own-plaintext record. */
const OWN_PLAINTEXT_KEYS = [
  "messageUuid",
  "conversationUuid",
  "wirePrefix",
  "createdAt",
  "plaintext",
] as const;

/**
 * Parse the closed own-plaintext record, rejecting a missing/extra key, a non-string id or time, a
 * `wirePrefix` that is not a string and a `plaintext` that is not an object.
 *
 * `wirePrefix` is a wire index the store keeps; the projection drops it.
 */
function parseOwnPlaintext(raw: string): FscpV2OwnPlaintext {
  const what = "own plaintext";
  const record = parseJsonObject(raw, what);
  if (!hasClosedKeys(record, OWN_PLAINTEXT_KEYS)) {
    throw malformedAnswer(what);
  }
  const plaintext = record.plaintext;
  if (
    typeof record.messageUuid !== "string" ||
    typeof record.conversationUuid !== "string" ||
    typeof record.wirePrefix !== "string" ||
    typeof record.createdAt !== "string" ||
    typeof plaintext !== "object" ||
    plaintext === null ||
    Array.isArray(plaintext)
  ) {
    throw malformedAnswer(what);
  }
  return {
    messageUuid: record.messageUuid,
    conversationUuid: record.conversationUuid,
    createdAt: record.createdAt,
    plaintext: plaintext as Record<string, unknown>,
  };
}

/** Parse an own-plaintext answer; the wasm `None` crosses as `null` or `undefined`. */
function parseOwnPlaintextAnswer(raw: string | null | undefined): FscpV2OwnPlaintext | null {
  if (raw === null || raw === undefined) return null;
  return parseOwnPlaintext(raw);
}

/** Exact closed key set of an approve-device answer. */
const APPROVE_DEVICE_ANSWER_KEYS = [
  "approvingDeviceUuid",
  "newDeviceKeyId",
  "newDeviceSigningEd25519PublicKeyBase64Url",
  "newDeviceSigningMlDsa65PublicKeyBase64Url",
  "approvalSignatureBase64Url",
  "approvalMlDsa65SignatureBase64Url",
] as const;

/**
 * Parse the closed approve-device answer, rejecting a non-object, a missing/extra key and a value
 * of the wrong JSON type.
 */
function parseApproveDeviceDto(raw: string): FscpV2ApproveDeviceRequestDto {
  const what = "approve-device answer";
  const record = parseJsonObject(raw, what);
  if (
    !hasClosedKeys(record, APPROVE_DEVICE_ANSWER_KEYS) ||
    typeof record.approvingDeviceUuid !== "string" ||
    typeof record.newDeviceKeyId !== "string" ||
    typeof record.newDeviceSigningEd25519PublicKeyBase64Url !== "string" ||
    typeof record.newDeviceSigningMlDsa65PublicKeyBase64Url !== "string" ||
    typeof record.approvalSignatureBase64Url !== "string" ||
    typeof record.approvalMlDsa65SignatureBase64Url !== "string"
  ) {
    throw malformedAnswer(what);
  }
  return {
    approvingDeviceUuid: record.approvingDeviceUuid,
    newDeviceKeyId: record.newDeviceKeyId,
    newDeviceSigningEd25519PublicKeyBase64Url:
      record.newDeviceSigningEd25519PublicKeyBase64Url,
    newDeviceSigningMlDsa65PublicKeyBase64Url:
      record.newDeviceSigningMlDsa65PublicKeyBase64Url,
    approvalSignatureBase64Url: record.approvalSignatureBase64Url,
    approvalMlDsa65SignatureBase64Url: record.approvalMlDsa65SignatureBase64Url,
  };
}

/** Exact closed key set of a device request proof answer. */
const DEVICE_REQUEST_PROOF_KEYS = [
  "deviceUuid",
  "timestampUnixSeconds",
  "nonceBase64Url",
  "ed25519SignatureBase64Url",
  "mlDsa65SignatureBase64Url",
] as const;

/**
 * Parse the closed device request proof answer, rejecting a non-object, a missing/extra key and a
 * value of the wrong JSON type.
 */
function parseDeviceRequestProof(raw: string): FscpV2DeviceRequestProof {
  const what = "device request proof";
  const record = parseJsonObject(raw, what);
  if (
    !hasClosedKeys(record, DEVICE_REQUEST_PROOF_KEYS) ||
    typeof record.deviceUuid !== "string" ||
    typeof record.timestampUnixSeconds !== "number" ||
    !Number.isInteger(record.timestampUnixSeconds) ||
    typeof record.nonceBase64Url !== "string" ||
    typeof record.ed25519SignatureBase64Url !== "string" ||
    typeof record.mlDsa65SignatureBase64Url !== "string"
  ) {
    throw malformedAnswer(what);
  }
  return {
    deviceUuid: record.deviceUuid,
    timestampUnixSeconds: record.timestampUnixSeconds,
    nonceBase64Url: record.nonceBase64Url,
    ed25519SignatureBase64Url: record.ed25519SignatureBase64Url,
    mlDsa65SignatureBase64Url: record.mlDsa65SignatureBase64Url,
  };
}

/** Exact closed key set of a prepared D2D target answer. */
const D2D_TARGET_PREPARED_KEYS = ["deviceUuid", "deviceKeyId", "fingerprintHex"] as const;

/**
 * Parse the closed D2D target answer, rejecting a non-object, a missing/extra key and a value of
 * the wrong JSON type.
 */
function parseD2dTargetPrepared(raw: string): FscpV2D2dTargetPrepared {
  const what = "device-to-device target";
  const record = parseJsonObject(raw, what);
  if (
    !hasClosedKeys(record, D2D_TARGET_PREPARED_KEYS) ||
    typeof record.deviceUuid !== "string" ||
    typeof record.deviceKeyId !== "string" ||
    typeof record.fingerprintHex !== "string"
  ) {
    throw malformedAnswer(what);
  }
  return {
    deviceUuid: record.deviceUuid,
    deviceKeyId: record.deviceKeyId,
    fingerprintHex: record.fingerprintHex,
  };
}

/**
 * Parse the `DeviceToDeviceRecoveryEnvelopeV2` answer: a JSON object whose protocol keys stay open.
 */
function parseD2dRecoveryEnvelope(raw: string): Record<string, unknown> {
  return parseJsonObject(raw, "device-to-device recovery envelope");
}

/** Bridge the raw handle to the typed session surface. */
function createFacade(raw: FscpWasmV2Handle, glue: FscpWasmGlue): FscpV2Facade {
  return {
    isDurable: () => guarded(() => raw.is_durable()),
    persist: () => guardedAsync(() => raw.persist()),
    ensureMaterial: (spec) =>
      guarded(() => parseMaterialState(raw.ensure_material(serializeMaterialSpec(spec)))),
    deviceBundle: () => guarded(() => parseDeviceBundle(raw.device_bundle())),
    pendingDeviceBundle: () => guarded(() => parseDeviceBundle(raw.pending_device_bundle())),
    activeDeviceBundle: () => guarded(() => parseDeviceBundle(raw.active_device_bundle())),
    applyD2dEnvelope: (request) =>
      guardedAsync(async () =>
        parseD2dApplied(raw.apply_d2d_envelope(serializeApplyD2dRequest(request))),
      ),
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
    receiveDmChecked: (request) =>
      guardedAsync(async () => {
        const answer = await raw.receive_dm_checked(serializeReceiveRequest(request));
        return parseCheckedReceiveOutcome(answer);
      }),
    receiveDmPreview: (request) =>
      guardedAsync(async () => {
        const answer = await raw.receive_dm_preview(serializeReceiveRequest(request));
        return parseCheckedReceiveOutcome(answer);
      }),
    retryPendingSend: (messageUuid, outcome, regeneratedMessageUuid) =>
      guardedAsync(async () =>
        parseSendRetryAction(
          await raw.retry_pending_send(messageUuid, outcome, regeneratedMessageUuid),
        ),
      ),
    approveDevice: (request) =>
      guarded(() =>
        parseApproveDeviceDto(raw.approve_device(serializeApproveDeviceRequest(request))),
      ),
    signDeviceProof: (method, pathAndQuery) =>
      guarded(() => parseDeviceRequestProof(raw.sign_device_proof(method, pathAndQuery))),
    prepareD2dTarget: (request) =>
      guardedAsync(async () =>
        parseD2dTargetPrepared(await raw.prepare_d2d_target(serializeD2dTargetRequest(request))),
      ),
    sendD2dRecovery: (request) =>
      guardedAsync(async () =>
        parseD2dRecoveryEnvelope(await raw.send_d2d_recovery(serializeD2dSendRequest(request))),
      ),
    setTransport: (handler) => installFscpTransport(glue, handler),
    bootstrapEpoch: (request) =>
      guardedAsync(async () =>
        parseBootstrapOutcome(await raw.bootstrap_epoch(serializeBootstrapRequest(request))),
      ),
    discardPendingBootstrap: () => guardedAsync(() => raw.bootstrap_discard()),
    restoreKeyBackup: (request) =>
      guardedAsync(async () =>
        parseBackupRestored(
          await raw.restore_key_backup(
            JSON.stringify({
              password: request.password,
              primaryKeyEpochId: request.primaryKeyEpochId,
            }),
          ),
        ),
      ),
    rotateKeyBackupPassphrase: (request) =>
      guardedAsync(async () =>
        parseRotateBackupPassphraseAnswer(
          await raw.rotate_key_backup_passphrase(
            JSON.stringify({
              oldPassword: request.oldPassword,
              newPassword: request.newPassword,
              updatedAt: request.updatedAt,
            }),
          ),
        ),
      ),
    ownPlaintext: (messageUuid) =>
      guardedAsync(async () => parseOwnPlaintextAnswer(await raw.own_plaintext(messageUuid))),
    ownPlaintextForWire: (wire) =>
      guardedAsync(async () => parseOwnPlaintextAnswer(await raw.own_plaintext_for_wire(wire))),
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
  return createFacade(guarded(() => new Handle(ownerUserUuid)), glue);
}

/**
 * Remove the durable `fscp.v2` envelope of `profileId` from the origin namespace.
 *
 * The host calls this only after opening a foreign or unreadable durable store failed; the
 * namespace holds one envelope AAD-bound to its owner, so the previous account's document is
 * dropped before the current account starts from an empty store.
 *
 * Same-origin only: any script of the origin can erase the IndexedDB state directly, so this
 * export is not an authorization gate (`documents/known/security.md` `fscp-web-clear-exports`).
 */
export async function clearFscpV2Store(
  glue: FscpWasmGlue,
  profileId: string,
): Promise<void> {
  await guardedAsync(() => glue.fscp_v2_store_clear(profileId));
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
  return createFacade(raw, glue);
}
