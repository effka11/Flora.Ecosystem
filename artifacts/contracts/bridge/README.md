# `artifacts/contracts/bridge` — bridge schema SoT

Bridge schema between the Mobile UI host and `flora-client-ffi` (`ADR-22`,
`next_architecture.md` §8.1, [`ffi_abi.md`](../../../documents/security/ffi_abi.md)).

## Contents

| File | Provenance | Notes |
| --- | --- | --- |
| `bridge_abi_version.schema.json` | hand-authored (JSON Schema 2020-12) | ABI **envelope only** (W0b) |
| `bridge.schema.json` | hand-authored | command/event DTOs, `$defs` only (P7-1a; version 2 adds the async surface, version 3 the material lifecycle, version 4 the FCS-2 directed sessions, version 15 the token-free session/auth and authenticated API proxy surface) |
| `fixtures/bridge_abi_version.green.json` | hand-authored | valid envelope |
| `fixtures/bridge_abi_version.red.json` | hand-authored | invalid envelope |
| `fixtures/bridge_handshake.*.json` | hand-authored | green handshake; red: blank build id, zero version, unknown field |
| `fixtures/session_state.*.json` | hand-authored | green authenticated state; red: missing field, unknown status |
| `fixtures/state_snapshot.*.json` | hand-authored | green snapshot; red: missing generation |
| `fixtures/state_snapshot_request.*.json` | hand-authored | green request; red: empty list, unknown kind |
| `fixtures/command_result.*.json` | hand-authored | green result; red: unknown status, negative request id |
| `fixtures/drop_counters.*.json` | hand-authored | green counters; red: negative counter |
| `fixtures/bridge_transport_request.*.json` | hand-authored | green peer-key read; red: unknown operation, negative transport id |
| `fixtures/bridge_transport_response.*.json` | hand-authored | green answer; red: unknown outcome, status out of 100..=599 |
| `fixtures/fscp_resolve_request.*.json` | hand-authored | green resolve; red: blank owner, unknown field |
| `fixtures/fscp_sync_on_login_request.*.json` | hand-authored | green login sync; red: missing flag |
| `fixtures/fscp_check_epoch_request.*.json` | hand-authored | green epoch check; red: negative epoch |
| `fixtures/fscp_bootstrap_result.*.json` | hand-authored | green token-free result; red: unknown status |
| `fixtures/fscp_bootstrap_event.*.json` | hand-authored | green login-sync outcome; red: missing bootstrap |
| `fixtures/fscp_epoch_event.*.json` | hand-authored | green verdict; red: unknown status |
| `fixtures/fscp_material_request.*.json` | hand-authored | green owner query; red: blank owner |
| `fixtures/fscp_material_event.*.json` | hand-authored | green token-free status; red: negative request id |
| `fixtures/session_sign_out_request.*.json` | hand-authored | green sign-out wipe; red: missing wipe flag |
| `fixtures/session_sign_in_request.*.json` | hand-authored | green identifier + password; red: missing password, token-shaped field |
| `fixtures/session_two_factor_*_request.*.json` | hand-authored | green password/code variants; red: blank input |
| `fixtures/session_register*_request.*.json` | hand-authored | green register/verify/cancel; red: missing email/code, blank email |
| `fixtures/session_password_reset_*_request.*.json` | hand-authored | green start/verify/complete; red: blank email/password, missing code |
| `fixtures/session_complete_profile_request.*.json` | hand-authored | green display name + username; red: missing username |
| `fixtures/session_auth_result.*.json` | hand-authored | green authenticated/rejected; red: unknown status/error code, unknown field, negative id, invariant breaks |
| `fixtures/bridge_api_request.*.json` | hand-authored | green GET with null body; red: unknown method, origin path, origin field |
| `fixtures/bridge_api_response.*.json` | hand-authored | green status + allowlisted headers; red: status out of 100..=599, cookie-shaped field |
| `fixtures/bridge_api_response_headers.*.json` | hand-authored | green allowlisted headers; red: credential header |
| `fixtures/bridge_api_transfer_metadata.*.json` | hand-authored | green non-secret metadata; red: negative content length |
| `fixtures/bridge_api_upload_request.*.json` | hand-authored | green sandbox handle + metadata; red: missing handle, file body field |
| `fixtures/bridge_api_download_request.*.json` | hand-authored | green sandbox handle + metadata; red: origin path, missing metadata |
| `fixtures/fscp_v2_material_ensure_request.*.json` | hand-authored | green material request (FCS-2); red: undeclared key-shaped field |
| `fixtures/fscp_v2_material_state.*.json` | hand-authored | green token-free material state; red: negative request id |
| `fixtures/fscp_v2_handshake.*.json` | hand-authored | green PQXDH handshake DTO; red: missing ML-KEM ciphertext |
| `fixtures/fscp_v2_establish_outbound_request.*.json` | hand-authored | green initiator establishment; red: missing owner |
| `fixtures/fscp_v2_establish_inbound_request.*.json` | hand-authored | green responder establishment; red: missing handshake |
| `fixtures/fscp_v2_session.*.json` | hand-authored | green outbound session event; red: undeclared ratchet state |
| `fixtures/fscp_v2_send_dm_request.*.json` | hand-authored | green directed-session send; red: plaintext is not an object |
| `fixtures/fscp_v2_sent.*.json` | hand-authored | green persisted wire; red: negative request id |
| `fixtures/fscp_v2_receive_dm_request.*.json` | hand-authored | green inbound wire; red: unknown sender device status |
| `fixtures/fscp_v2_received.*.json` | hand-authored | green stored verdict with plaintext; red: unknown outcome |

## Scope

- `bridge_abi_version` (W0b) is the handshake envelope: `bridge_abi_version` (uint32, `minimum: 1`)
  and `ui_build_id` (string, `minLength: 1`, `maxLength: 128`), both required, closed.
- `bridge.schema.json` (P7-1a) declares `$defs` only: no route, no transport. The `#[repr(C)]`
  frame header, the numeric event/command kinds and the delivery policy are ABI of
  `flora-client-ffi` (`include/flora_client_ffi.h`), not domain contracts.
- `BridgeHandshake` is field-for-field the published envelope (snake_case, frozen by the W0b
  fixtures); every other definition is camelCase and closed, with explicit nulls for absent
  values.
- **Version 2 (async surface, additive):** v1 definitions, their fields, event/command numbers
  and layouts are unchanged, so `BRIDGE_ABI_VERSION` stays 1; the schema revision is
  `BRIDGE_SCHEMA_VERSION = 2`.
- **Host transport seam.** `BridgeTransportRequestDto` (payload of `transport.request`) carries a
  closed `BridgeTransportOperation` (no URL), the owner subject for peer reads and the JSON body
  text; `BridgeTransportResponseDto` (payload of `transport.response`) carries the outcome
  (`ok`/`network`/`timeout`/`protocol`), a nullable 100..=599 status and a nullable body. The host
  glue owns origin, paths, credentials and the HTTP timeout; no transport field may carry a token,
  key or secret (the generator rejects credential-looking field names).
- **Async FSCP commands.** `FscpResolveRequest`/`FscpSyncOnLoginRequest`/`FscpCheckEpochRequest`
  are inputs (`accountPassword` is a user input, never echoed back); typed outcomes arrive as
  `FscpBootstrapEventDto`/`FscpEpochEventDto` immediately before `command.completed`. Private key
  material never crosses: `hasLocalMaterial` reports existence, public keys are the published
  halves.
- **Version 3 (local material lifecycle, additive).** `FscpMaterialRequest` is the payload of
  `fscp.materialStatus` and `fscp.clearMaterial`; `FscpMaterialEventDto` is the token-free answer
  (`hasLocalMaterial`, `deviceUuidFromServer`, `hasDevicePair`, normalized owner — never a key).
  `SessionSignOutRequest` is the optional `session.sign_out` payload: `wipeLocalMaterial` erases
  the named profile, or every stored profile when `ownerUserUuid` is null, and the completion
  arrives only after the erase. An empty sign-out payload keeps the v1 behavior.
- **Version 4 (FCS-2 directed sessions, additive).** `FscpV2MaterialEnsureRequest` is the
  payload of `fscp.v2.materialEnsure` (device identity and pre-key ids, never a key);
  `FscpV2MaterialStateDto` is its token-free answer (`deviceKeyId`, `hasMaterial`).
  `FscpV2EstablishOutboundRequest`/`FscpV2EstablishInboundRequest` establish the initiator and
  responder sides of one PQXDH handshake (`FscpV2HandshakeDto` is the public transcript), and
  `FscpV2SessionDto` reports the stored `sessionId` (the handshake is non-null for an outbound
  establishment only). `FscpV2SendDmRequest` carries the plaintext as a compact JSON object,
  the per-recipient sessions and the `deviceKeyId` policy snapshot; `FscpV2SentDto` returns the
  exact persisted `fscp2:` wire. `FscpV2ReceiveDmRequest` feeds one wire plus the verified
  sender facts, and `FscpV2ReceivedDto` reports the closed `FscpV2ReceiveOutcome`
  (`opened`/`stored`/`dropped`/`rejected`) with the plaintext for the first two only. Ratchet
  state, private keys and tokens never cross the bridge. The v4 fixtures are shape fixtures:
  the base64url values are placeholders, not test vectors.
- The inbound command payload limit is `FFI_MAX_PAYLOAD` (256 KiB, `include/flora_client_ffi.h`),
  raised additively so one `fscp2:` wire plus its recipient set fits one frame.
- `SessionStateDto` is token-free: `expiresAtMs`, `requiresProfileCompletion` and
  `twoFactorEnabled` are non-null only for `authenticated`; `challengeError` is non-null only for
  `twoFactorPending`.
- `StateSnapshotRequest.kinds` names at least one `BridgeStateKind`, no duplicates; the FFI
  ignores kinds it does not know.
- `StateSnapshotDto.generation` is the critical-state generation; a gap tells the UI to resync.
  `requestId` is null for producer-initiated snapshots.
- Counters (`DropCountersDto`, transport ids, `requestId`, FSCP epoch/sequence) are `uint64`
  inside the JS safe-integer range.

- **Version 12 (password-backed backup, additive):** the account password is the v2 backup
  passphrase for new records; `FscpV2BootstrapEpochWithPasswordRequest`,
  `FscpV2RestoreKeyBackupRequest`, `FscpV2RotateKeyBackupPassphraseRequest` and
  `FscpV2BackupOutcomeDto` (closed status/code enums) back commands 26–28 and event 23.
  Passwords are user input only in command payloads and never appear in outcomes, events or
  errors; private keys, backup plaintext and derived keys never cross the bridge. The opt-in
  `requireNewDeviceApproval` setting (default off, trusted-device approval on demand) belongs to
  Auth/Messaging and adds no wire field.
- **Version 13 (per-request device proof, additive):** command 29 `fscp.v2.signDeviceProof`
  (`FscpV2SignDeviceProofRequest`: `ownerUserUuid`, `method`, `pathAndQuery`) signs the §3.4
  canonical request proof with the stored device keys and answers event 24 `fscp.v2.deviceProof`
  (`FscpV2DeviceProofDto`: `requestId`, `deviceUuid`, `timestampUnixSeconds`, `nonceBase64Url`,
  `ed25519SignatureBase64Url`, `mlDsa65SignatureBase64Url`). Private keys never cross the bridge.
  `COUNT = 24`, `all_events_mask = 0xffffff`.
- **Version 14 (core-orchestrated proof fields, additive):** `BridgeTransportRequestDto` gains
  nullable `method`, `pathAndQuery` and `deviceProof` (all fields required, explicit `null`
  when not core-signed). The native core signs the per-request proof itself for `postEpochs` and
  `keyBackup.get`/`keyBackup.put` and passes the exact uppercase method, exact path+query and
  header value to the host transport; the host sends them verbatim and attaches
  `X-Flora-Device-Proof`. No new kind numbers; on the v14 slice `BRIDGE_SCHEMA_VERSION = 14`.
- **Version 15 (session/auth and API proxy contract, additive, bridge ABI 2):**
  `BRIDGE_SCHEMA_VERSION = 15` and `BRIDGE_ABI_VERSION = 2` (the C FFI envelope ABI stays 1);
  the host accepts bridge ABI N and N-1 at handshake and refuses anything else. The token-free
  session surface is `SessionSignInRequest`, `SessionTwoFactorPasswordRequest`/
  `SessionTwoFactorCodeRequest`, `SessionRegisterRequest`/`SessionRegisterVerifyRequest`/
  `SessionRegisterCancelRequest`, `SessionPasswordResetStartRequest`/`Verify`/`Complete`,
  `SessionCompleteProfileRequest` and `SessionAuthResultDto` with closed `SessionAuthStatus` and
  `SessionAuthErrorCode` (rejected carries a code, accepted carries null). Passwords/codes are
  user input only and server tokens stay in the core. The authenticated API proxy is
  `BridgeApiRequestDto`/`BridgeApiResponseDto` (closed `BridgeHttpMethod`, origin-less relative
  `pathAndQuery`, nullable JSON-text body, status 100..=599, allowlisted
  `BridgeApiResponseHeadersDto`) plus `BridgeApiUploadRequestDto`/`BridgeApiDownloadRequestDto`
  with a host-owned opaque `fileHandle` and `BridgeApiTransferMetadataDto`; file bytes and bodies
  larger than `FFI_MAX_PAYLOAD` never cross the bridge. The schema validator rejects
  credential-looking field names (`token`, `secret`, `privateKey`, `authorization`, `cookie`).
  Command/event kind numbers and the runtime wiring are fixed in
  `documents/security/ffi_abi.md` (§1.1, §2.3, §2.5): commands 30–43
  (`session.sign_in`, `session.two_factor_password`, `session.two_factor_code`,
  `session.register`, `session.register_verify`, `session.register_cancel`,
  `session.password_reset_start`/`verify`/`complete`, `session.complete_profile`,
  `session.refresh`, `api.request`, `api.upload`, `api.download`), events 25
  `session.auth` (`SessionAuthResultDto`) and 26 `api.response`
  (`BridgeApiResponseDto`), and the host-call boundary
  `flora_ffi_set_host_services` (HTTP execute/transfer, DPoP signer, TokenStore)
  with `FFI_HOST_ERROR = -13`; `FFI_ABI_VERSION` stays 1.

## Codegen

```sh
cargo run -p flora-contracts-schema -- generate
cargo run -p flora-contracts-schema -- generate --check
```

Rust: `products/flora_client/crates/flora_client_bridge_contracts/src/generated/bridge.rs`
(checked in). `cargo run -p flora-contracts-schema -- check` validates the schema, the closed
inventory and every green/red fixture against both the schema and the generated types.
