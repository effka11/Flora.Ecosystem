"""Server §7 sequence vector: `fscp_v2_wire_validator_v1`.

Test-only construction of the 56 frozen cases
(`documents/plan/fscp_v2_wire_validator_plan.md` §2.5). The module builds the
exact wire bytes and declares the expected `{httpStatus, code}` from
`documents/security/fscp_v2.md` §16. It never validates a case, never compares
with the Rust implementation and never imports production code, Rust, ctypes,
cffi or subprocess.

Fixture model (`fixtureSchema: 1`): `devices[]`, `leases[]` and `storedSends[]`
map to `FscpV2DeviceRecord`, `FscpV2LeaseRow` and `FscpV2StoredSend`; `users`
and `epochs` map to the primary epoch and `FscpV2EpochIdentity`. A fixture may
`extends` exactly one base fixture (one level); `devicesAppend`, `leasesAppend`
and `storedSendsAppend` add rows with new keys, `deviceStatusOverrides` and
`primaryEpochOverrides` patch an existing row. `resolve_fixtures` is the
reference resolver for that model.

Wire-only fixtures (F13, F17, F18) alias their base state: the defect lives in
`cases[].input`.

F-labels of §2.5: `golden_dm` F0, `golden_dm_handshake` F1,
`two_sender_devices` F2, `two_receiver_devices` F3, `stored_replay` F4,
`stored_conflict` F5, `sender_devices_17` F6, `receiver_devices_17` F7,
`revoked_receiver_device` F8, `expired_lease` F9, `foreign_lease` F10,
`registry_key_mismatch` F11, `stale_bundle_revision` F12, `account_rebind` F13,
`sender_record_missing`/`sender_record_pending`/`sender_record_revoked` F14,
`sender_primary_other` F15, `old_epoch_sender_device` F16,
`unknown_recipient` F17, `receiver_one_omitted` F18.
"""

from __future__ import annotations

import copy
import datetime
from typing import Any

import canonical
import device_bundle
import envelope
import ids
import primitives
import self_test

VECTOR_ID = "fscp_v2_wire_validator_v1"
FSCP_PROTOCOL_VERSION = 2
MESSAGE_ENVELOPE_VERSION = 2
FIXTURE_SCHEMA = 1
GENERATOR = "tools/fscp_harness/generate_goldens.py"
DESCRIPTION = "Серверная последовательность §7: позитив, негативы и stable §16 codes."
SPEC = "documents/security/fscp_v2.md §7, §16"

WIRE_PREFIX = envelope.WIRE_PREFIX
WIRE_PREFIX_V1 = "fscp1:"
CRYPTO_SUITE = envelope.CRYPTO_SUITE

# Normative limits (§7, §8, §18); the harness constants mirror `fscp_core`.
MAX_WIRE_CHARS = envelope.MAX_WIRE_CHARS
MAX_INNER_BYTES = envelope.MAX_INNER_BYTES
MAX_RECIPIENTS = envelope.MAX_RECIPIENTS
MAX_ACTIVE_DEVICES_PER_EPOCH = envelope.MAX_ACTIVE_DEVICES_PER_EPOCH
MAX_BODY_CIPHER_BYTES = envelope.MAX_BODY_CIPHER_BYTES
MIN_BODY_CIPHER_BYTES = envelope.MIN_BODY_CIPHER_BYTES
MAX_RECIPIENT_ENTRY_BYTES = envelope.MAX_RECIPIENT_ENTRY_BYTES
MAX_COUNTER = envelope.MAX_COUNTER
# §7.7b freshness window and §3.2 retained bundle revision window.
FRESHNESS_SECONDS = 300
RETAINED_BUNDLE_REVISION_WINDOW_SECONDS = 1800

# §16 stable codes used by this vector.
MALFORMED = "messaging.e2e.wire.malformed_envelope"
UNSUPPORTED = "messaging.e2e.wire.unsupported_suite"
TOO_LARGE = "messaging.e2e.wire.envelope_too_large"
LIMIT = "messaging.e2e.wire.recipients_limit_exceeded"
INCOMPLETE = "messaging.e2e.wire.recipients_incomplete"
CONFLICT = "messaging.e2e.wire.message_uuid_conflict"
LEASE_EXPIRED = "messaging.e2e.wire.prekey_lease_expired"

REJECT_CODES = {
    MALFORMED: 400,
    UNSUPPORTED: 400,
    TOO_LARGE: 400,
    LIMIT: 400,
    INCOMPLETE: 409,
    CONFLICT: 409,
    LEASE_EXPIRED: 400,
}

RULE_RANGE = "§7.1-§7.16"
RULE_STEPS = (
    "§7.1",
    "§7.2",
    "§7.3",
    "§7.4",
    "§7.5",
    "§7.5a",
    "§7.6",
    "§7.7",
    "§7.7a",
    "§7.7b",
    "§7.8",
    "§7.9",
    "§7.10",
    "§7.11",
    "§7.12",
    "§7.13",
    "§7.14",
    "§7.15",
    "§7.16",
    "§16",
)
ALLOWED_RULES = frozenset((RULE_RANGE, *RULE_STEPS))

SURFACES = ("send_service", "send_dispatch")

# §2.5 case order; the artifact must contain exactly these cases.
CASE_IDS = (
    "valid_baseline",
    "dual_wire_mismatch",
    "empty_wire",
    "wrong_prefix_service",
    "wrong_prefix_dispatch",
    "oversized_wire",
    "oversized_inner_json",
    "invalid_base64url",
    "invalid_json",
    "json_root_not_object",
    "duplicate_json_key",
    "non_canonical_number",
    "version_1_in_fscp2",
    "crypto_suite_not_fcs2",
    "authenticated_sender_mismatch",
    "message_uuid_not_v7",
    "created_at_non_canonical",
    "conversation_uuid_mismatch",
    "sender_device_missing",
    "sender_device_pending",
    "sender_device_revoked",
    "non_current_envelope_epoch",
    "exact_replay_before_registry_and_freshness",
    "message_uuid_conflict",
    "stale_created_at",
    "future_created_at",
    "freshness_boundary_accept",
    "more_than_32_recipients",
    "more_than_16_sender_devices",
    "more_than_16_receiver_devices",
    "missing_self_copy",
    "unknown_recipient_device",
    "revoked_recipient_device",
    "receiver_set_incomplete",
    "duplicate_recipient",
    "unsorted_recipients",
    "foreign_recipient_user",
    "old_epoch_sender_device_active",
    "recipient_device_key_id_mismatch",
    "counter_out_of_range",
    "handshake_without_bundle",
    "bundle_without_handshake",
    "bundle_non_empty_opk_pool",
    "bundle_signature_invalid",
    "prekey_expired_reserved",
    "prekey_foreign_lease_owner",
    "body_ciphertext_too_short",
    "body_ciphertext_oversize",
    "body_nonce_wrong_length",
    "body_aead_name_unsupported",
    "wrapped_body_key_wrong_length",
    "sender_signing_key_registry_mismatch",
    "sender_signature_invalid",
    "account_identity_rebind",
    "bundle_revision_outside_window",
    "frank_tag_wrong_length",
)

# §2.5 closing paragraph: domains the frozen case set must express.
REQUIRED_DOMAINS = (
    "valid_baseline",
    "wrong_prefix_service",
    "wrong_prefix_dispatch",
    "version_1_in_fscp2",
    "invalid_base64url",
    "invalid_json",
    "non_canonical_number",
    "oversized_wire",
    "oversized_inner_json",
    "more_than_32_recipients",
    "missing_self_copy",
    "unknown_recipient_device",
    "revoked_recipient_device",
    "duplicate_recipient",
    "stale_created_at",
    "future_created_at",
    "crypto_suite_not_fcs2",
    "handshake_without_bundle",
    "bundle_non_empty_opk_pool",
    "frank_tag_wrong_length",
)

FIXTURE_NAMES = (
    "golden_dm",
    "golden_dm_handshake",
    "two_sender_devices",
    "two_receiver_devices",
    "stored_replay",
    "stored_conflict",
    "sender_devices_17",
    "receiver_devices_17",
    "revoked_receiver_device",
    "expired_lease",
    "foreign_lease",
    "registry_key_mismatch",
    "stale_bundle_revision",
    "account_rebind",
    "sender_record_missing",
    "sender_record_pending",
    "sender_record_revoked",
    "sender_primary_other",
    "old_epoch_sender_device",
    "unknown_recipient",
    "receiver_one_omitted",
)

# Identities and epochs (canonical lowercase UUIDs; §8).
SENDER = "11111111-1111-4111-8111-111111111111"
SENDER_DEVICE = "22222222-2222-4222-8222-222222222222"
SENDER_DEVICE_2 = "55555555-5555-4555-8555-555555555555"
SENDER_DEVICE_OLD_EPOCH = "66666666-6666-4666-8666-666666666666"
RECEIVER = "33333333-3333-4333-8333-333333333333"
RECEIVER_DEVICE = "44444444-4444-4444-8444-444444444444"
RECEIVER_DEVICE_2 = "77777777-7777-4777-8777-777777777777"
FOREIGN_USER = "88888888-8888-4888-8888-888888888888"
FOREIGN_DEVICE = "99999999-9999-4999-8999-999999999999"

SENDER_EPOCH = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
SENDER_EPOCH_2 = "abababab-abab-4bab-8bab-abababababab"
RECEIVER_EPOCH = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
FOREIGN_EPOCH = "cccccccc-cccc-4ccc-8ccc-cccccccccccc"
PATH_CONVERSATION = "dddddddd-dddd-5ddd-8ddd-dddddddddddd"

MESSAGE_UUID = "0192f3a4-5b6c-7d8e-9f01-23456789abcd"
MESSAGE_KEY_ID = "0192f3a4-5b6c-7abc-8def-23456789abcd"
PERSISTED_MESSAGE_UUID = "0192f3a4-5b6c-7def-8abc-23456789abcd"
LEASE_ID = "e5e5e5e5-5555-4555-8555-e5e5e5e5e5e5"
RECEIVER_OPK_ID = "a1a1a1a1-1111-4111-8111-a1a1a1a1a1a1"
SENDER_OPK_ID = "b2b2b2b2-2222-4222-8222-b2b2b2b2b2b2"

SERVER_NOW = "2026-11-27T12:34:56.789Z"
CREATED_AT = SERVER_NOW
CLIENT_CREATED_AT = "2026-11-27T12:34:50.123Z"
STORED_CREATED_AT = "2026-11-01T00:00:00.000Z"
RECEIVER_LEASE_EXPIRES_AT = "2026-11-27T13:34:56.789Z"

PLAINTEXT = {
    "type": "blocks",
    "version": 2,
    "blocks": [{"kind": "text", "body": "wire validator"}],
    "clientCreatedAt": CLIENT_CREATED_AT,
    "frankingKeyBase64Url": None,
}


def _shift_ms(timestamp: str, delta_ms: int) -> str:
    """Shift an exact §8 UTC timestamp by whole milliseconds."""

    parsed = datetime.datetime.strptime(timestamp, "%Y-%m-%dT%H:%M:%S.%fZ")
    shifted = parsed + datetime.timedelta(milliseconds=delta_ms)
    return (
        shifted.strftime("%Y-%m-%dT%H:%M:%S.")
        + f"{shifted.microsecond // 1000:03d}Z"
    )


def _flip_base64url(value: str) -> str:
    """Flip one bit of a decoded base64url value, keeping its length."""

    raw = bytearray(ids.b64u_decode(value))
    raw[0] ^= 0x01
    return ids.b64u(bytes(raw))


def _raw_wire(payload: bytes) -> str:
    return WIRE_PREFIX + ids.b64u(payload)


def _minimal_wire(**fields: Any) -> str:
    """Container-level payload: enough to reach one §7.2–§7.5 check."""

    return _raw_wire(canonical.canonical_json(fields))


def _reject(code: str) -> dict[str, Any]:
    return {"outcome": "reject", "httpStatus": REJECT_CODES[code], "code": code}


def _accept(*, replayed: bool = False) -> dict[str, Any]:
    expected: dict[str, Any] = {"outcome": "accept"}
    if replayed:
        expected["replayed"] = True
    return expected


class _Model:
    """Deterministic bundles, fixtures and wires for the frozen case table."""

    def __init__(self) -> None:
        self.conversation_uuid = ids.conversation_uuid_dm(SENDER, RECEIVER)
        self.account_seeds = {
            "acct-s": (
                self_test._seed("wire-validator account identity ed25519 acct-s"),
                self_test._seed("wire-validator account identity ml-dsa acct-s"),
            ),
            "acct-s2": (
                self_test._seed("wire-validator account identity ed25519 acct-s2"),
                self_test._seed("wire-validator account identity ml-dsa acct-s2"),
            ),
            "acct-r": (
                self_test._seed("wire-validator account identity ed25519 acct-r"),
                self_test._seed("wire-validator account identity ml-dsa acct-r"),
            ),
            "acct-rebind": (
                self_test._seed("wire-validator account identity ed25519 acct-rebind"),
                self_test._seed("wire-validator account identity ml-dsa acct-rebind"),
            ),
        }
        self.signing_seeds: dict[str, tuple[bytes, bytes]] = {}
        self.bundles: dict[tuple[Any, ...], dict[str, Any]] = {}
        self.identities: dict[str, dict[str, str]] = {}
        self.body_key = self_test._seed("wire-validator body key")
        self.body_nonce = self_test._seed("wire-validator body nonce")[:24]
        self.signing_rnd = self_test._seed("wire-validator envelope signature rnd")

        self.bundle_sender_envelope = self._bundle(
            user=SENDER,
            device=SENDER_DEVICE,
            epoch=SENDER_EPOCH,
            account="acct-s",
            signing="sender",
            device_tag="sender",
            one_time_pre_key_ids=(),
        )
        self.w0 = self._build_w0()
        self.w3 = self._build_w3()
        self.w1 = self._build_w1()

    # ------------------------------------------------------------- identities

    def _signing(self, tag: str) -> tuple[bytes, bytes]:
        seeds = self.signing_seeds.get(tag)
        if seeds is None:
            seeds = (
                self_test._seed(f"wire-validator device signing ed25519 {tag}"),
                self_test._seed(f"wire-validator device signing ml-dsa {tag}"),
            )
            self.signing_seeds[tag] = seeds
        return seeds

    def _identity(self, account: str) -> dict[str, str]:
        cached = self.identities.get(account)
        if cached is not None:
            return copy.deepcopy(cached)
        ed_seed, ml_seed = self.account_seeds[account]
        identity = {
            "ed25519": ids.b64u(primitives.ed25519_public_key(ed_seed)),
            "mlDsa65": ids.b64u(primitives.ml_dsa_65_keypair(ml_seed)[0]),
        }
        self.identities[account] = identity
        return copy.deepcopy(identity)

    # ---------------------------------------------------------------- bundles

    def _bundle(
        self,
        *,
        user: str,
        device: str,
        epoch: str,
        account: str,
        signing: str,
        device_tag: str,
        revision: int = 1,
        one_time_pre_key_ids: tuple[str, ...] = (),
    ) -> dict[str, Any]:
        key = (
            user,
            device,
            epoch,
            account,
            signing,
            device_tag,
            revision,
            one_time_pre_key_ids,
        )
        cached = self.bundles.get(key)
        if cached is not None:
            return cached
        acct_ed, acct_ml = self.account_seeds[account]
        sign_ed, sign_ml = self._signing(signing)
        bundle = device_bundle.build_active_bundle(
            user_uuid=user,
            device_uuid=device,
            key_epoch_id=epoch,
            account_identity_ed25519_seed=acct_ed,
            account_identity_ml_dsa_seed=acct_ml,
            device_signing_ed25519_seed=sign_ed,
            device_signing_ml_dsa_seed=sign_ml,
            identity_dh_seed=self_test._seed(
                f"wire-validator identity dh {device_tag}"
            ),
            signed_pre_key_id=self._signed_pre_key_id(device_tag),
            signed_pre_key_dh_seed=self_test._seed(
                f"wire-validator signed pre-key dh {device_tag}"
            ),
            signed_pre_key_ml_kem_seed=self_test._kem_seed(
                f"wire-validator signed pre-key ml-kem {device_tag}"
            ),
            one_time_pre_keys=[
                {
                    "preKeyId": pre_key_id,
                    "dhSeed": self_test._seed(
                        f"wire-validator opk dh {device_tag} {pre_key_id}"
                    ),
                    "mlKemSeed": self_test._kem_seed(
                        f"wire-validator opk ml-kem {device_tag} {pre_key_id}"
                    ),
                }
                for pre_key_id in one_time_pre_key_ids
            ],
            preview_key=None,
            bundle_revision=revision,
            device_ml_dsa_rnd=self_test._seed(
                f"wire-validator bundle device rnd {device_tag}"
            ),
            account_ml_dsa_rnd=self_test._seed(
                f"wire-validator bundle account rnd {device_tag}"
            ),
        )
        self.bundles[key] = bundle
        return bundle

    def _signed_pre_key_id(self, device_tag: str) -> str:
        return self_test._uuid4(f"wire-validator signed pre-key {device_tag}")

    def _device_row(
        self,
        *,
        user: str,
        device: str,
        epoch: str,
        account: str,
        signing: str,
        device_tag: str,
        revision: int = 1,
        one_time_pre_key_ids: tuple[str, ...] = (),
        status: str = "active",
    ) -> dict[str, Any]:
        bundle = self._bundle(
            user=user,
            device=device,
            epoch=epoch,
            account=account,
            signing=signing,
            device_tag=device_tag,
            revision=revision,
            one_time_pre_key_ids=one_time_pre_key_ids,
        )
        return {
            "userUuid": user,
            "deviceUuid": device,
            "keyEpochId": epoch,
            "deviceKeyId": ids.device_key_id(user, device, epoch),
            "status": status,
            "bundleRevision": revision,
            "bundleCanonicalJson": canonical.canonical_json_str(bundle),
            "retained": [],
        }

    # ------------------------------------------------------------- recipients

    def _recipient(
        self,
        user: str,
        device: str,
        epoch: str,
        tag: str,
        handshake: dict[str, Any] | None = None,
    ) -> dict[str, Any]:
        return {
            "userUuid": user,
            "deviceUuid": device,
            "recipientDeviceKeyId": ids.device_key_id(user, device, epoch),
            "sessionIdBase64Url": ids.session_id(
                self_test._seed(f"wire-validator session {tag}")
            ),
            "dhSeed": self_test._seed(f"wire-validator ratchet dh {tag}"),
            "pn": 0,
            "n": 0,
            "chainKey": self_test._seed(f"wire-validator chain key {tag}"),
            "keyNonce": self_test._seed(f"wire-validator key nonce {tag}")[:24],
            "handshake": handshake,
        }

    def _policy(
        self,
        sender_devices: list[tuple[str, str, str]],
        receiver_devices: list[tuple[str, str, str]],
    ) -> dict[str, Any]:
        def refs(devices: list[tuple[str, str, str]]) -> list[dict[str, str]]:
            return [
                {
                    "userUuid": user,
                    "deviceUuid": device,
                    "deviceKeyId": ids.device_key_id(user, device, epoch),
                }
                for user, device, epoch in devices
            ]

        return {
            "senderUserUuid": SENDER,
            "senderDeviceUuid": SENDER_DEVICE,
            "receiverUserUuid": RECEIVER,
            "senderDevices": refs(sender_devices),
            "receiverDevices": refs(receiver_devices),
            "senderOtherEpochDevices": [],
        }

    # ------------------------------------------------------------------ wires

    def _build(
        self,
        *,
        recipients: list[dict[str, Any]],
        sender_device_key_bundle: dict[str, Any] | None,
        policy: dict[str, Any] | None,
        frank_tag: str | None = None,
    ) -> dict[str, Any]:
        return envelope.build_envelope(
            conversation_uuid=self.conversation_uuid,
            message_uuid=MESSAGE_UUID,
            message_key_id=MESSAGE_KEY_ID,
            key_epoch_id=SENDER_EPOCH,
            sender_user_uuid=SENDER,
            sender_device_uuid=SENDER_DEVICE,
            created_at=CREATED_AT,
            plaintext=PLAINTEXT,
            body_key=self.body_key,
            body_nonce=self.body_nonce,
            recipients=recipients,
            sender_signing_ed25519_seed=self._signing("sender")[0],
            sender_signing_ml_dsa_seed=self._signing("sender")[1],
            sender_signing_ml_dsa_rnd=self.signing_rnd,
            sender_device_key_bundle=sender_device_key_bundle,
            policy=policy,
            frank_tag=frank_tag,
        )

    def _base_policy(self) -> dict[str, Any]:
        return self._policy(
            sender_devices=[(SENDER, SENDER_DEVICE, SENDER_EPOCH)],
            receiver_devices=[(RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH)],
        )

    def _build_w0(self) -> dict[str, Any]:
        return self._build(
            recipients=[
                self._recipient(SENDER, SENDER_DEVICE, SENDER_EPOCH, "self"),
                self._recipient(RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH, "receiver"),
            ],
            sender_device_key_bundle=None,
            policy=self._base_policy(),
        )


    def _build_w3(self) -> dict[str, Any]:
        policy = self._policy(
            sender_devices=[(SENDER, SENDER_DEVICE, SENDER_EPOCH)],
            receiver_devices=[
                (RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH),
                (RECEIVER, RECEIVER_DEVICE_2, RECEIVER_EPOCH),
            ],
        )
        return self._build(
            recipients=[
                self._recipient(SENDER, SENDER_DEVICE, SENDER_EPOCH, "self"),
                self._recipient(RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH, "receiver"),
                self._recipient(
                    RECEIVER, RECEIVER_DEVICE_2, RECEIVER_EPOCH, "receiver-2"
                ),
            ],
            sender_device_key_bundle=None,
            policy=policy,
        )

    def _build_w1(self) -> dict[str, Any]:
        receiver_entry = self._recipient(
            RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH, "receiver"
        )
        handshake = envelope.build_handshake(
            session_id=receiver_entry["sessionIdBase64Url"],
            recipient_device_key_id=receiver_entry["recipientDeviceKeyId"],
            recipient_signed_pre_key_id=self._signed_pre_key_id("receiver"),
            recipient_one_time_pre_key_id=RECEIVER_OPK_ID,
            ephemeral_seed=self_test._seed("wire-validator handshake ephemeral"),
            kem_seed=self_test._kem_seed("wire-validator handshake kem"),
            encaps_random=self_test._seed("wire-validator handshake encaps"),
        )
        receiver_entry["handshake"] = handshake
        return self._build(
            recipients=[
                self._recipient(SENDER, SENDER_DEVICE, SENDER_EPOCH, "self"),
                receiver_entry,
            ],
            sender_device_key_bundle=self.bundle_sender_envelope,
            policy=self._base_policy(),
        )

    def _resign(self, obj: dict[str, Any]) -> dict[str, Any]:
        without_signature = {
            key: value for key, value in obj.items() if key != "senderSignature"
        }
        preimage = envelope.signature_preimage(
            canonical.canonical_json(without_signature)
        )
        signature = envelope.hybrid_sign(
            self._signing("sender")[0],
            self._signing("sender")[1],
            self.signing_rnd,
            preimage,
        )
        resigned = copy.deepcopy(without_signature)
        resigned["senderSignature"] = signature
        return resigned

    def _wire(self, obj: dict[str, Any]) -> str:
        return WIRE_PREFIX + ids.b64u(canonical.canonical_json(obj))

    def _mutated_wire(
        self,
        base: dict[str, Any],
        mutate: Any,
        *,
        resign: bool = True,
    ) -> str:
        obj = copy.deepcopy(base)
        mutate(obj)
        if resign:
            obj = self._resign(obj)
        return self._wire(obj)

    # --------------------------------------------------------------- fixtures

    def _users(self) -> dict[str, Any]:
        return {
            SENDER: {"primaryEpochId": SENDER_EPOCH},
            RECEIVER: {"primaryEpochId": RECEIVER_EPOCH},
        }

    def _epochs(self) -> dict[str, Any]:
        return {
            SENDER_EPOCH: {
                "userUuid": SENDER,
                "identity": self._identity("acct-s"),
            },
            SENDER_EPOCH_2: {
                "userUuid": SENDER,
                "identity": self._identity("acct-s2"),
            },
            RECEIVER_EPOCH: {
                "userUuid": RECEIVER,
                "identity": self._identity("acct-r"),
            },
        }

    def _sender_row(self, *, revision: int = 1, signing: str = "sender") -> dict:
        return self._device_row(
            user=SENDER,
            device=SENDER_DEVICE,
            epoch=SENDER_EPOCH,
            account="acct-s",
            signing=signing,
            device_tag=signing,
            revision=revision,
        )

    def _receiver_row(self) -> dict:
        return self._device_row(
            user=RECEIVER,
            device=RECEIVER_DEVICE,
            epoch=RECEIVER_EPOCH,
            account="acct-r",
            signing="receiver",
            device_tag="receiver",
            one_time_pre_key_ids=(RECEIVER_OPK_ID,),
        )

    def _receiver_row_2(self) -> dict:
        return self._device_row(
            user=RECEIVER,
            device=RECEIVER_DEVICE_2,
            epoch=RECEIVER_EPOCH,
            account="acct-r",
            signing="receiver-2",
            device_tag="receiver-2",
        )

    def _standalone(self, devices: list[dict], leases: list[dict]) -> dict:
        return {
            "serverNow": SERVER_NOW,
            "users": self._users(),
            "epochs": self._epochs(),
            "devices": devices,
            "leases": leases,
            "storedSends": [],
        }

    def _lease(
        self, *, expires_at: str, reserved_by_device_uuid: str
    ) -> dict[str, Any]:
        return {
            "userUuid": RECEIVER,
            "keyEpochId": RECEIVER_EPOCH,
            "deviceUuid": RECEIVER_DEVICE,
            "preKeyId": RECEIVER_OPK_ID,
            "recipientDeviceKeyId": ids.device_key_id(
                RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH
            ),
            "state": "reserved",
            "leaseId": LEASE_ID,
            "reservedByDeviceUuid": reserved_by_device_uuid,
            "expiresAt": expires_at,
            "consumedSenderDeviceUuid": None,
            "consumedSessionId": None,
        }

    def _stored_row(
        self, *, wire_sha256_hex: str, encrypted_for_sender: str
    ) -> dict[str, Any]:
        return {
            "senderUserUuid": SENDER,
            "wireMessageUuid": MESSAGE_UUID,
            "wireSha256Hex": wire_sha256_hex,
            "persistedMessageUuid": PERSISTED_MESSAGE_UUID,
            "receiverUserUuid": RECEIVER,
            "createdAt": STORED_CREATED_AT,
            "encryptedForSender": encrypted_for_sender,
        }

    def _extra_device(self, owner: str, tag: str) -> dict:
        device = self_test._uuid4(f"wire-validator {tag}")
        return self._device_row(
            user=owner,
            device=device,
            epoch=SENDER_EPOCH if owner == SENDER else RECEIVER_EPOCH,
            account="acct-s" if owner == SENDER else "acct-r",
            signing=tag,
            device_tag=tag,
        )

    def _fixtures(self) -> dict[str, Any]:
        w0_wire = self.w0["wire"]
        w0_sha256 = primitives.sha256(w0_wire.encode("utf-8")).hex()
        other_sha256 = primitives.sha256((w0_wire + "x").encode("utf-8")).hex()

        base = {
            "serverNow": SERVER_NOW,
            "users": self._users(),
            "epochs": self._epochs(),
            "devices": [self._sender_row(), self._receiver_row()],
            "leases": [],
            "storedSends": [],
        }
        valid_lease = self._lease(
            expires_at=RECEIVER_LEASE_EXPIRES_AT,
            reserved_by_device_uuid=SENDER_DEVICE,
        )
        expired_lease = self._lease(
            expires_at=_shift_ms(SERVER_NOW, -1000),
            reserved_by_device_uuid=SENDER_DEVICE,
        )
        foreign_lease = self._lease(
            expires_at=RECEIVER_LEASE_EXPIRES_AT,
            reserved_by_device_uuid=SENDER_DEVICE_2,
        )
        revoked_sender = {
            "userUuid": SENDER,
            "deviceUuid": SENDER_DEVICE,
            "status": "revoked",
        }
        fixtures: dict[str, Any] = {
            "golden_dm": base,
            "golden_dm_handshake": {
                "extends": "golden_dm",
                "leasesAppend": [valid_lease],
            },
            "two_sender_devices": {
                "extends": "golden_dm",
                "devicesAppend": [
                    self._device_row(
                        user=SENDER,
                        device=SENDER_DEVICE_2,
                        epoch=SENDER_EPOCH,
                        account="acct-s",
                        signing="sender-2",
                        device_tag="sender-2",
                    )
                ],
            },
            "two_receiver_devices": {
                "extends": "golden_dm",
                "devicesAppend": [self._receiver_row_2()],
            },
            "stored_replay": {
                "extends": "golden_dm",
                "deviceStatusOverrides": [revoked_sender],
                "storedSendsAppend": [
                    self._stored_row(
                        wire_sha256_hex=w0_sha256,
                        encrypted_for_sender=w0_wire,
                    )
                ],
            },
            "stored_conflict": {
                "extends": "golden_dm",
                "storedSendsAppend": [
                    self._stored_row(
                        wire_sha256_hex=other_sha256,
                        encrypted_for_sender=w0_wire,
                    )
                ],
            },
            "sender_devices_17": {
                "extends": "golden_dm",
                "devicesAppend": [
                    self._extra_device(SENDER, f"sender-extra-{index}")
                    for index in range(1, 17)
                ],
            },
            "receiver_devices_17": {
                "extends": "golden_dm",
                "devicesAppend": [
                    self._extra_device(RECEIVER, f"receiver-extra-{index}")
                    for index in range(1, 17)
                ],
            },
            "revoked_receiver_device": {
                "extends": "golden_dm",
                "devicesAppend": [self._receiver_row_2()],
                "deviceStatusOverrides": [
                    {
                        "userUuid": RECEIVER,
                        "deviceUuid": RECEIVER_DEVICE_2,
                        "status": "revoked",
                    }
                ],
            },
            "expired_lease": {
                "extends": "golden_dm",
                "leasesAppend": [expired_lease],
            },
            "foreign_lease": {
                "extends": "golden_dm",
                "leasesAppend": [foreign_lease],
            },
            "registry_key_mismatch": self._standalone(
                [
                    self._sender_row(signing="sender-k2"),
                    self._receiver_row(),
                ],
                [],
            ),
            "stale_bundle_revision": self._standalone(
                [self._sender_row(revision=2), self._receiver_row()],
                [valid_lease],
            ),
            "account_rebind": {
                "extends": "golden_dm",
                "leasesAppend": [valid_lease],
            },
            "sender_record_missing": self._standalone(
                [self._receiver_row()], []
            ),
            "sender_record_pending": {
                "extends": "golden_dm",
                "deviceStatusOverrides": [
                    {
                        "userUuid": SENDER,
                        "deviceUuid": SENDER_DEVICE,
                        "status": "pending",
                    }
                ],
            },
            "sender_record_revoked": {
                "extends": "golden_dm",
                "deviceStatusOverrides": [revoked_sender],
            },
            "sender_primary_other": {
                "extends": "golden_dm",
                "primaryEpochOverrides": [
                    {"userUuid": SENDER, "primaryEpochId": SENDER_EPOCH_2}
                ],
            },
            "old_epoch_sender_device": {
                "extends": "golden_dm",
                "devicesAppend": [
                    self._device_row(
                        user=SENDER,
                        device=SENDER_DEVICE_OLD_EPOCH,
                        epoch=SENDER_EPOCH_2,
                        account="acct-s2",
                        signing="sender-old",
                        device_tag="sender-old",
                    )
                ],
            },
            "unknown_recipient": {"extends": "golden_dm"},
            "receiver_one_omitted": {
                "extends": "golden_dm",
                "devicesAppend": [self._receiver_row_2()],
            },
        }
        return fixtures

    # ------------------------------------------------------------------ cases

    def _case(
        self,
        case_id: str,
        rule: str,
        fixture: str,
        *,
        wire: str,
        expected: dict[str, Any],
        surface: str = "send_service",
        server_now: str = SERVER_NOW,
        authenticated_sender_uuid: str = SENDER,
        conversation_uuid: str | None = None,
        encrypted_for_sender: str | None = None,
    ) -> dict[str, Any]:
        return {
            "caseId": case_id,
            "rule": rule,
            "surface": surface,
            "fixture": fixture,
            "input": {
                "authenticatedSenderUuid": authenticated_sender_uuid,
                "conversationUuid": (
                    self.conversation_uuid
                    if conversation_uuid is None
                    else conversation_uuid
                ),
                "encryptedForReceiver": wire,
                "encryptedForSender": (
                    wire if encrypted_for_sender is None else encrypted_for_sender
                ),
                "serverNow": server_now,
            },
            "expected": expected,
        }

    def _cases(self) -> list[dict[str, Any]]:
        w0_wire = self.w0["wire"]
        w0_envelope = self.w0["envelope"]
        w1_wire = self.w1["wire"]
        w1_envelope = self.w1["envelope"]
        w3_wire = self.w3["wire"]

        v1_tail = w0_wire[len(WIRE_PREFIX) :]
        wire_v1 = WIRE_PREFIX_V1 + v1_tail

        # §7.3 non-canonical number: keep the envelope shape, break `"n": 0`.
        w0_text = canonical.canonical_json_str(w0_envelope)
        number_index = w0_text.index('"n":0')
        non_canonical_wire = _raw_wire(
            (
                w0_text[:number_index]
                + '"n":1e0'
                + w0_text[number_index + len('"n":0') :]
            ).encode("utf-8")
        )

        # §7.5a createdAt without milliseconds (the signature is re-made).
        def break_created_at(obj: dict[str, Any]) -> None:
            obj["createdAt"] = "2026-11-27T12:34:56Z"

        # §7.7 conflict: same `messageUuid`, different wire bytes.
        def resend_with_other_bytes(obj: dict[str, Any]) -> None:
            obj["createdAt"] = _shift_ms(SERVER_NOW, 1000)

        # §7.8 duplicates/order: one structural defect per wire.
        def duplicate_receiver(obj: dict[str, Any]) -> None:
            obj["recipients"].append(copy.deepcopy(obj["recipients"][1]))

        def swap_recipients(obj: dict[str, Any]) -> None:
            obj["recipients"][0], obj["recipients"][1] = (
                obj["recipients"][1],
                obj["recipients"][0],
            )

        # §7.9 recipientDeviceKeyId of another device.
        def foreign_device_key_id(obj: dict[str, Any]) -> None:
            obj["recipients"][1]["recipientDeviceKeyId"] = ids.device_key_id(
                SENDER, SENDER_DEVICE, SENDER_EPOCH
            )

        # §7.9 counter above 2^31-1.
        def counter_overflow(obj: dict[str, Any]) -> None:
            obj["recipients"][1]["ratchetHeader"]["n"] = MAX_COUNTER + 1

        # §7.11 body ciphertext boundaries.
        def short_body(obj: dict[str, Any]) -> None:
            obj["ciphertextBase64Url"] = ids.b64u(bytes(MIN_BODY_CIPHER_BYTES - 1))

        def oversize_body(obj: dict[str, Any]) -> None:
            obj["ciphertextBase64Url"] = ids.b64u(
                bytes(MAX_BODY_CIPHER_BYTES + 1)
            )

        # §7.11 body nonce/aead name.
        def short_body_nonce(obj: dict[str, Any]) -> None:
            obj["aead"]["nonceBase64Url"] = ids.b64u(bytes(23))

        def unknown_aead_name(obj: dict[str, Any]) -> None:
            obj["aead"]["name"] = "chacha20-poly1305"

        # §7.12 wrapped body key of 47 bytes.
        def short_wrapped_body_key(obj: dict[str, Any]) -> None:
            obj["recipients"][1]["wrappedBodyKeyBase64Url"] = ids.b64u(bytes(47))

        # §7.10 handshake and envelope bundle consistency.
        def drop_bundle(obj: dict[str, Any]) -> None:
            obj["senderDeviceKeyBundle"] = None

        def drop_handshakes(obj: dict[str, Any]) -> None:
            for recipient in obj["recipients"]:
                recipient["handshake"] = None

        def bundle_with_opk_pool(obj: dict[str, Any]) -> None:
            obj["senderDeviceKeyBundle"] = self._bundle(
                user=SENDER,
                device=SENDER_DEVICE,
                epoch=SENDER_EPOCH,
                account="acct-s",
                signing="sender",
                device_tag="sender",
                one_time_pre_key_ids=(SENDER_OPK_ID,),
            )

        def broken_bundle_signature(obj: dict[str, Any]) -> None:
            obj["senderDeviceKeyBundle"]["deviceSignature"][
                "ed25519Base64Url"
            ] = _flip_base64url(
                obj["senderDeviceKeyBundle"]["deviceSignature"][
                    "ed25519Base64Url"
                ]
            )

        def rebound_account_identity(obj: dict[str, Any]) -> None:
            obj["senderDeviceKeyBundle"] = self._bundle(
                user=SENDER,
                device=SENDER_DEVICE,
                epoch=SENDER_EPOCH,
                account="acct-rebind",
                signing="sender",
                device_tag="sender",
            )

        # §7.14 tampered envelope signature (lengths stay valid).
        def broken_sender_signature(obj: dict[str, Any]) -> None:
            obj["senderSignature"]["ed25519Base64Url"] = _flip_base64url(
                obj["senderSignature"]["ed25519Base64Url"]
            )

        # §7.15 frank tag of 31 bytes; the envelope is built with a valid tag.
        frank_tag_wire = self._build(
            recipients=[
                self._recipient(SENDER, SENDER_DEVICE, SENDER_EPOCH, "self"),
                self._recipient(RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH, "receiver"),
            ],
            sender_device_key_bundle=None,
            policy=self._base_policy(),
            frank_tag=ids.b64u(self_test._seed("wire-validator frank tag")),
        )["envelope"]

        def short_frank_tag(obj: dict[str, Any]) -> None:
            obj["frankTagBase64Url"] = ids.b64u(
                self_test._seed("wire-validator short frank tag")[:31]
            )

        # §7.8 wires with a foreign user, an unknown receiver device and 33 entries.
        foreign_wire = self._build(
            recipients=[
                self._recipient(SENDER, SENDER_DEVICE, SENDER_EPOCH, "self"),
                self._recipient(RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH, "receiver"),
                self._recipient(
                    FOREIGN_USER, FOREIGN_DEVICE, FOREIGN_EPOCH, "foreign"
                ),
            ],
            sender_device_key_bundle=None,
            policy=None,
        )["wire"]
        unknown_device = self_test._uuid4("wire-validator unknown receiver device")
        unknown_wire = self._build(
            recipients=[
                self._recipient(SENDER, SENDER_DEVICE, SENDER_EPOCH, "self"),
                self._recipient(RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH, "receiver"),
                self._recipient(
                    RECEIVER, unknown_device, RECEIVER_EPOCH, "unknown-receiver"
                ),
            ],
            sender_device_key_bundle=None,
            policy=None,
        )["wire"]
        recipients_33 = self._build(
            recipients=[
                self._recipient(SENDER, SENDER_DEVICE, SENDER_EPOCH, "self"),
                self._recipient(RECEIVER, RECEIVER_DEVICE, RECEIVER_EPOCH, "receiver"),
                *[
                    self._recipient(
                        RECEIVER,
                        self_test._uuid4(f"wire-validator recipient-{index}"),
                        RECEIVER_EPOCH,
                        f"recipient-{index}",
                    )
                    for index in range(1, 32)
                ],
            ],
            sender_device_key_bundle=None,
            policy=None,
        )["wire"]

        cases = [
            self._case(
                "valid_baseline",
                RULE_RANGE,
                "golden_dm_handshake",
                wire=w1_wire,
                expected=_accept(),
            ),
            self._case(
                "dual_wire_mismatch",
                "§7.1",
                "golden_dm",
                wire=w0_wire,
                expected=_reject(MALFORMED),
                encrypted_for_sender=w0_wire + "x",
            ),
            self._case(
                "empty_wire",
                "§7.2",
                "golden_dm",
                wire="",
                expected=_reject(MALFORMED),
            ),
            self._case(
                "wrong_prefix_service",
                "§7.2",
                "golden_dm",
                wire=wire_v1,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "wrong_prefix_dispatch",
                "§16",
                "golden_dm",
                wire=wire_v1,
                expected=_reject(UNSUPPORTED),
                surface="send_dispatch",
            ),
            self._case(
                "oversized_wire",
                "§7.2",
                "golden_dm",
                wire=WIRE_PREFIX + "A" * (MAX_WIRE_CHARS + 1),
                expected=_reject(TOO_LARGE),
            ),
            self._case(
                "oversized_inner_json",
                "§7.3",
                "golden_dm",
                wire=_raw_wire(b"A" * (MAX_INNER_BYTES + 1)),
                expected=_reject(TOO_LARGE),
            ),
            self._case(
                "invalid_base64url",
                "§7.3",
                "golden_dm",
                wire=WIRE_PREFIX + "%%%",
                expected=_reject(MALFORMED),
            ),
            self._case(
                "invalid_json",
                "§7.3",
                "golden_dm",
                wire=_raw_wire(b"not json"),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "json_root_not_object",
                "§7.3",
                "golden_dm",
                wire=_raw_wire(b"[]"),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "duplicate_json_key",
                "§7.3",
                "golden_dm",
                wire=_raw_wire(
                    b'{"cryptoSuite":"FCS-2","version":2,"version":2}'
                ),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "non_canonical_number",
                "§7.3",
                "golden_dm",
                wire=non_canonical_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "version_1_in_fscp2",
                "§7.4",
                "golden_dm",
                wire=_minimal_wire(version=1, cryptoSuite=CRYPTO_SUITE),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "crypto_suite_not_fcs2",
                "§7.4",
                "golden_dm",
                wire=_minimal_wire(version=2, cryptoSuite="FCS-1"),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "authenticated_sender_mismatch",
                "§7.5",
                "golden_dm",
                wire=_minimal_wire(
                    version=2,
                    cryptoSuite=CRYPTO_SUITE,
                    senderUserUuid=SENDER,
                    messageUuid=MESSAGE_UUID,
                ),
                expected=_reject(MALFORMED),
                authenticated_sender_uuid=RECEIVER,
            ),
            self._case(
                "message_uuid_not_v7",
                "§7.5a",
                "golden_dm",
                wire=_minimal_wire(
                    version=2,
                    cryptoSuite=CRYPTO_SUITE,
                    senderUserUuid=SENDER,
                    messageUuid=RECEIVER_DEVICE_2,
                ),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "created_at_non_canonical",
                "§7.5a",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, break_created_at),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "conversation_uuid_mismatch",
                "§7.6",
                "golden_dm",
                wire=w0_wire,
                expected=_reject(MALFORMED),
                conversation_uuid=PATH_CONVERSATION,
            ),
            self._case(
                "sender_device_missing",
                "§7.5",
                "sender_record_missing",
                wire=w0_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "sender_device_pending",
                "§7.5",
                "sender_record_pending",
                wire=w0_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "sender_device_revoked",
                "§7.5",
                "sender_record_revoked",
                wire=w0_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "non_current_envelope_epoch",
                "§7.7a",
                "sender_primary_other",
                wire=w0_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "exact_replay_before_registry_and_freshness",
                "§7.7",
                "stored_replay",
                wire=w0_wire,
                expected=_accept(replayed=True),
                server_now=_shift_ms(SERVER_NOW, 48 * 60 * 60 * 1000),
            ),
            self._case(
                "message_uuid_conflict",
                "§7.7",
                "stored_conflict",
                wire=self._mutated_wire(w0_envelope, resend_with_other_bytes),
                expected=_reject(CONFLICT),
            ),
            self._case(
                "stale_created_at",
                "§7.7b",
                "golden_dm",
                wire=w0_wire,
                expected=_reject(MALFORMED),
                server_now=_shift_ms(SERVER_NOW, FRESHNESS_SECONDS * 1000 + 1),
            ),
            self._case(
                "future_created_at",
                "§7.7b",
                "golden_dm",
                wire=w0_wire,
                expected=_reject(MALFORMED),
                server_now=_shift_ms(SERVER_NOW, -(FRESHNESS_SECONDS * 1000 + 1)),
            ),
            self._case(
                "freshness_boundary_accept",
                "§7.7b",
                "golden_dm",
                wire=w0_wire,
                expected=_accept(),
                server_now=_shift_ms(SERVER_NOW, FRESHNESS_SECONDS * 1000),
            ),
            self._case(
                "more_than_32_recipients",
                "§7.8",
                "golden_dm",
                wire=recipients_33,
                expected=_reject(LIMIT),
            ),
            self._case(
                "more_than_16_sender_devices",
                "§7.8",
                "sender_devices_17",
                wire=w0_wire,
                expected=_reject(LIMIT),
            ),
            self._case(
                "more_than_16_receiver_devices",
                "§7.8",
                "receiver_devices_17",
                wire=w0_wire,
                expected=_reject(LIMIT),
            ),
            self._case(
                "missing_self_copy",
                "§7.8",
                "two_sender_devices",
                wire=w0_wire,
                expected=_reject(INCOMPLETE),
            ),
            self._case(
                "unknown_recipient_device",
                "§7.8",
                "unknown_recipient",
                wire=unknown_wire,
                expected=_reject(INCOMPLETE),
            ),
            self._case(
                "revoked_recipient_device",
                "§7.8",
                "revoked_receiver_device",
                wire=w3_wire,
                expected=_reject(INCOMPLETE),
            ),
            self._case(
                "receiver_set_incomplete",
                "§7.8",
                "receiver_one_omitted",
                wire=w0_wire,
                expected=_reject(INCOMPLETE),
            ),
            self._case(
                "duplicate_recipient",
                "§7.8",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, duplicate_receiver),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "unsorted_recipients",
                "§7.8",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, swap_recipients),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "foreign_recipient_user",
                "§7.8",
                "golden_dm",
                wire=foreign_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "old_epoch_sender_device_active",
                "§7.8",
                "old_epoch_sender_device",
                wire=w0_wire,
                expected=_reject(INCOMPLETE),
            ),
            self._case(
                "recipient_device_key_id_mismatch",
                "§7.9",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, foreign_device_key_id),
                expected=_reject(INCOMPLETE),
            ),
            self._case(
                "counter_out_of_range",
                "§7.9",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, counter_overflow),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "handshake_without_bundle",
                "§7.10",
                "golden_dm_handshake",
                wire=self._mutated_wire(w1_envelope, drop_bundle),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "bundle_without_handshake",
                "§7.10",
                "golden_dm_handshake",
                wire=self._mutated_wire(w1_envelope, drop_handshakes),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "bundle_non_empty_opk_pool",
                "§7.10",
                "golden_dm_handshake",
                wire=self._mutated_wire(w1_envelope, bundle_with_opk_pool),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "bundle_signature_invalid",
                "§7.10",
                "golden_dm_handshake",
                wire=self._mutated_wire(w1_envelope, broken_bundle_signature),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "prekey_expired_reserved",
                "§7.10",
                "expired_lease",
                wire=w1_wire,
                expected=_reject(LEASE_EXPIRED),
            ),
            self._case(
                "prekey_foreign_lease_owner",
                "§7.10",
                "foreign_lease",
                wire=w1_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "body_ciphertext_too_short",
                "§7.11",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, short_body),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "body_ciphertext_oversize",
                "§7.11",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, oversize_body),
                expected=_reject(TOO_LARGE),
            ),
            self._case(
                "body_nonce_wrong_length",
                "§7.11",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, short_body_nonce),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "body_aead_name_unsupported",
                "§7.11",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, unknown_aead_name),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "wrapped_body_key_wrong_length",
                "§7.12",
                "golden_dm",
                wire=self._mutated_wire(w0_envelope, short_wrapped_body_key),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "sender_signing_key_registry_mismatch",
                "§7.13",
                "registry_key_mismatch",
                wire=w0_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "sender_signature_invalid",
                "§7.14",
                "golden_dm",
                wire=self._mutated_wire(
                    w0_envelope, broken_sender_signature, resign=False
                ),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "account_identity_rebind",
                "§7.10",
                "account_rebind",
                wire=self._mutated_wire(
                    w1_envelope, rebound_account_identity
                ),
                expected=_reject(MALFORMED),
            ),
            self._case(
                "bundle_revision_outside_window",
                "§7.13",
                "stale_bundle_revision",
                wire=w1_wire,
                expected=_reject(MALFORMED),
            ),
            self._case(
                "frank_tag_wrong_length",
                "§7.15",
                "golden_dm",
                wire=self._mutated_wire(frank_tag_wire, short_frank_tag),
                expected=_reject(MALFORMED),
            ),
        ]
        return cases

    # ----------------------------------------------------------------- payload

    def payload(self) -> dict[str, Any]:
        return {
            "vectorId": VECTOR_ID,
            "fscpProtocolVersion": FSCP_PROTOCOL_VERSION,
            "messageEnvelopeVersion": MESSAGE_ENVELOPE_VERSION,
            "fixtureSchema": FIXTURE_SCHEMA,
            "description": DESCRIPTION,
            "spec": SPEC,
            "generator": GENERATOR,
            "provenance": _provenance(),
            "constants": {
                "maxWireChars": MAX_WIRE_CHARS,
                "maxInnerBytes": MAX_INNER_BYTES,
                "maxRecipients": MAX_RECIPIENTS,
                "maxActiveDevicesPerEpoch": MAX_ACTIVE_DEVICES_PER_EPOCH,
                "maxBodyCiphertextBytes": MAX_BODY_CIPHER_BYTES,
                "minBodyCiphertextBytes": MIN_BODY_CIPHER_BYTES,
                "maxRecipientEntryBytes": MAX_RECIPIENT_ENTRY_BYTES,
                "freshnessSeconds": FRESHNESS_SECONDS,
                "retainedBundleRevisionWindowSeconds": (
                    RETAINED_BUNDLE_REVISION_WINDOW_SECONDS
                ),
                "maxCounter": MAX_COUNTER,
            },
            "fixtures": self._fixtures(),
            "cases": self._cases(),
        }


def _provenance() -> dict[str, Any]:
    """Provenance block shared with the other harness goldens.

    Local import: `generate_goldens` imports this module for the golden writer.
    """

    import generate_goldens

    return generate_goldens._provenance()


def resolve_fixtures(
    fixtures: dict[str, Any],
) -> dict[str, dict[str, Any]]:
    """Resolve one level of `extends`; raise `ValueError` on a broken model."""

    resolved: dict[str, dict[str, Any]] = {}

    def device_key(row: dict[str, Any]) -> tuple[str, str]:
        return (row["userUuid"], row["deviceUuid"])

    def lease_key(row: dict[str, Any]) -> tuple[str, str, str, str]:
        return (
            row["userUuid"],
            row["keyEpochId"],
            row["deviceUuid"],
            row["preKeyId"],
        )

    def stored_key(row: dict[str, Any]) -> tuple[str, str]:
        return (row["senderUserUuid"], row["wireMessageUuid"])

    for name in fixtures:
        fixture = fixtures[name]
        base_name = fixture.get("extends")
        if base_name is None:
            state = {
                "serverNow": fixture["serverNow"],
                "users": copy.deepcopy(fixture["users"]),
                "epochs": copy.deepcopy(fixture["epochs"]),
                "devices": copy.deepcopy(fixture["devices"]),
                "leases": copy.deepcopy(fixture["leases"]),
                "storedSends": copy.deepcopy(fixture["storedSends"]),
            }
        else:
            if base_name not in resolved:
                raise ValueError(f"{name}: unknown extends {base_name!r}")
            if "extends" in fixtures[base_name]:
                raise ValueError(f"{name}: extends chain is longer than one level")
            state = copy.deepcopy(resolved[base_name])

        device_keys = {device_key(row) for row in state["devices"]}
        for row in fixture.get("devicesAppend", []):
            key = device_key(row)
            if key in device_keys:
                raise ValueError(f"{name}: duplicate device {key}")
            device_keys.add(key)
            state["devices"].append(copy.deepcopy(row))
        for override in fixture.get("deviceStatusOverrides", []):
            key = device_key(override)
            matches = [
                row for row in state["devices"] if device_key(row) == key
            ]
            if len(matches) != 1:
                raise ValueError(f"{name}: status override for unknown device {key}")
            matches[0]["status"] = override["status"]
        for override in fixture.get("primaryEpochOverrides", []):
            user = override["userUuid"]
            if user not in state["users"]:
                raise ValueError(f"{name}: primary epoch override for unknown user")
            state["users"][user]["primaryEpochId"] = override["primaryEpochId"]

        lease_keys = {lease_key(row) for row in state["leases"]}
        for row in fixture.get("leasesAppend", []):
            key = lease_key(row)
            if key in lease_keys:
                raise ValueError(f"{name}: duplicate lease {key}")
            lease_keys.add(key)
            state["leases"].append(copy.deepcopy(row))
        stored_keys = {stored_key(row) for row in state["storedSends"]}
        for row in fixture.get("storedSendsAppend", []):
            key = stored_key(row)
            if key in stored_keys:
                raise ValueError(f"{name}: duplicate stored send {key}")
            stored_keys.add(key)
            state["storedSends"].append(copy.deepcopy(row))
        resolved[name] = state
    return resolved


def build_vector() -> dict[str, Any]:
    """Build the frozen `fscp_v2_wire_validator_v1` artifact."""

    return _Model().payload()
