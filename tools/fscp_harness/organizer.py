"""FCS-2 organizer v2 (`fscporg2:`) reference — spec `fscp_v2.md` §8 and §13.

Test-only. The module pins the exact organizer envelope shape, the body/key AAD
lines, the hybrid-signature preimage, the per-device hybrid wrap
(`HKDF-SHA-256(salt, ss_x25519 ‖ ss_mlkem, info=key AAD)`), the canonical wire
and the negative cases. Every secret and nonce is injected by the caller, so
the output is fully deterministic.

The module never links the Rust implementation. Error labels in this file
describe the violated §13 rule; they are not wire error codes.
"""

from __future__ import annotations

import json
import re
import uuid
from typing import Any

import canonical
import ids
import primitives

WIRE_PREFIX = "fscporg2:"
CRYPTO_SUITE = "FCS-2"
AEAD_NAME = "xchacha20-poly1305"

STATE_AAD_DOMAIN = "flora.messaging.chat-organizer.v2"
KEY_AAD_DOMAIN = "flora.messaging.chat-organizer-key-envelope.v2"
SIGNATURE_DOMAIN = "flora.messaging.chat-organizer-signature.v2"

STATE_KEY_BYTES = 32
EPHEMERAL_PUBLIC_KEY_BYTES = 32
KEM_CIPHERTEXT_BYTES = 1088
SALT_BYTES = 32
AEAD_NONCE_BYTES = 24
WRAPPED_STATE_KEY_BYTES = 48

MAX_RECIPIENTS = 16
MAX_WIRE_CHARS = 300_000
MAX_INNER_BYTES = 220_000
MIN_BODY_CIPHER_BYTES = 16
MAX_BODY_CIPHER_BYTES = 65_536

STATE_TYPE = "chat-organizer"
STATE_VERSION = 2
MAX_STATE_ENTITIES = 64

ORGANIZER_KEYS = (
    "aead",
    "ciphertextBase64Url",
    "cryptoSuite",
    "keyEpochId",
    "ownerUserUuid",
    "recipients",
    "revision",
    "senderSignature",
    "senderSigningPublicKey",
    "updatedAt",
    "version",
)
RECIPIENT_KEYS = (
    "deviceUuid",
    "ephemeralPublicKeyBase64Url",
    "kemCiphertextBase64Url",
    "keyAead",
    "recipientDeviceKeyId",
    "saltBase64Url",
    "wrappedStateKeyBase64Url",
)
AEAD_KEYS = ("name", "nonceBase64Url")
SIGNATURE_KEYS = ("ed25519Base64Url", "mlDsa65Base64Url")

ENTITY_KEYS = (
    "avatarUri",
    "createdAtMs",
    "icon",
    "id",
    "kind",
    "label",
    "memberConversationUuids",
    "memberPeerUuids",
)
STATE_KEYS = (
    "archivedByConversation",
    "archivedByPeer",
    "clientUpdatedAt",
    "entities",
    "mutedByConversation",
    "mutedByPeer",
    "type",
    "version",
)

CREATED_AT_PATTERN = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$")


class OrganizerError(ValueError):
    """Raised when an organizer value violates a §13 rule."""

    def __init__(self, rule: str, detail: str) -> None:
        super().__init__(f"{rule}: {detail}")
        self.rule = rule
        self.detail = detail


def _fail(rule: str, detail: str) -> None:
    raise OrganizerError(rule, detail)


def _b64u(value: bytes) -> str:
    return ids.b64u(value)


def _lower_uuid(value: Any, rule: str = "uuid") -> str:
    if not isinstance(value, str):
        _fail(rule, "UUID must be a string")
    try:
        parsed = uuid.UUID(value)
    except ValueError as error:
        raise OrganizerError(rule, f"invalid UUID {value!r}") from error
    if str(parsed) != value:
        _fail(rule, f"UUID must be lowercase canonical form: {value!r}")
    if parsed.version not in (4, 5):
        _fail(rule, f"UUID version must be 4 or 5: {value!r}")
    return value


def require_created_at(value: Any, rule: str = "updated_at") -> str:
    """Exact §8 UTC form: `YYYY-MM-DDTHH:MM:SS.sssZ`."""

    if not isinstance(value, str) or not CREATED_AT_PATTERN.match(value):
        _fail(rule, "timestamp must be YYYY-MM-DDTHH:MM:SS.sssZ")
    try:
        import datetime

        datetime.datetime.strptime(value, "%Y-%m-%dT%H:%M:%S.%fZ")
    except ValueError as error:
        raise OrganizerError(rule, "timestamp is not a valid UTC instant") from error
    return value


def _require_int(value: Any, rule: str) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        _fail(rule, "value must be an integer")
    return value


def _decode_fixed(value: Any, length: int, rule: str = "key_length") -> bytes:
    if not isinstance(value, str):
        _fail(rule, "base64url value must be a string")
    if value == "" or "=" in value or "+" in value or "/" in value:
        _fail(rule, "base64url must be unpadded")
    try:
        decoded = ids.b64u_decode(value)
    except (ValueError, TypeError) as error:
        raise OrganizerError(rule, "value is not base64url") from error
    if _b64u(decoded) != value:
        _fail(rule, "base64url is not canonical")
    if len(decoded) != length:
        _fail(rule, f"value must decode to {length} bytes")
    return decoded


# ------------------------------------------------------------------ AAD lines


def state_aad(
    *,
    owner_user_uuid: str,
    key_epoch_id: str,
    revision: Any,
    updated_at: str,
) -> str:
    """`flora.messaging.chat-organizer.v2 | owner | epoch | revision | updatedAt`."""

    fields = [
        STATE_AAD_DOMAIN,
        _lower_uuid(owner_user_uuid),
        _lower_uuid(key_epoch_id),
        str(_require_int(revision, "revision")),
        require_created_at(updated_at),
    ]
    return " | ".join(fields)


def key_aad(
    *,
    owner_user_uuid: str,
    key_epoch_id: str,
    revision: Any,
    recipient_device_uuid: str,
    recipient_device_key_id: str,
) -> str:
    """Key-envelope AAD line of one `recipients[]` entry (§13)."""

    fields = [
        KEY_AAD_DOMAIN,
        _lower_uuid(owner_user_uuid),
        _lower_uuid(key_epoch_id),
        str(_require_int(revision, "revision")),
        _lower_uuid(recipient_device_uuid),
        _lower_uuid(recipient_device_key_id),
    ]
    return " | ".join(fields)


def recipient_device_key_id(owner_user_uuid: str, device_uuid: str, key_epoch_id: str) -> str:
    """`recipientDeviceKeyId` = §4 UUIDv5 device-key derivation."""

    return ids.device_key_id(owner_user_uuid, device_uuid, key_epoch_id)


# ------------------------------------------------------------- signature/wrap


def canonical_without_signature(envelope: dict[str, Any]) -> bytes:
    """Canonical JSON of the envelope without `senderSignature` (§8)."""

    unsigned = {key: value for key, value in envelope.items() if key != "senderSignature"}
    return canonical.canonical_json(unsigned)


def signature_preimage(envelope: dict[str, Any]) -> bytes:
    return SIGNATURE_DOMAIN.encode("utf-8") + b" | " + canonical_without_signature(
        envelope
    )


def wrap_key(
    *, x25519_shared: bytes, ml_kem_shared: bytes, salt: bytes, aad: str
) -> bytes:
    """`HKDF-SHA-256(salt 32 B, ss_x25519 ‖ ss_mlkem, info=key AAD, L=32)`."""

    if len(x25519_shared) != 32 or len(ml_kem_shared) != 32:
        _fail("key_length", "organizer shared secrets must be 32 bytes each")
    if len(salt) != SALT_BYTES:
        _fail("key_length", "organizer HKDF salt must be 32 bytes")
    return primitives.hkdf_sha256(
        ikm=x25519_shared + ml_kem_shared,
        salt=salt,
        info=aad.encode("utf-8"),
        length=STATE_KEY_BYTES,
    )


def encrypt_state(
    *, state_key: bytes, nonce: bytes, aad: str, padded_plaintext: str
) -> bytes:
    """Body XChaCha20-Poly1305 over the §6.2 padded state plaintext."""

    if len(state_key) != STATE_KEY_BYTES:
        _fail("key_length", "stateKey must be 32 bytes")
    if len(nonce) != AEAD_NONCE_BYTES:
        _fail("key_length", "body nonce must be 24 bytes")
    return primitives.xchacha20poly1305_encrypt(
        state_key, nonce, aad.encode("utf-8"), padded_plaintext.encode("utf-8")
    )


# ------------------------------------------------------------ state plaintext


def validate_state_plaintext(state: Any) -> None:
    """§13 plaintext: exact v1 `FscpOrganizerStatePlaintext` shape, forward-compat.

    Unknown fields and unknown `kind` values are ignored, so only the required
    shape and limits are enforced here.
    """

    if not isinstance(state, dict):
        _fail("state", "state plaintext must be an object")
    if state.get("type") != STATE_TYPE:
        _fail("state", 'state type must be "chat-organizer"')
    if state.get("version") != STATE_VERSION:
        _fail("state", "state version must be 2")
    entities = state.get("entities")
    if not isinstance(entities, list):
        _fail("state", "entities must be an array")
    if len(entities) > MAX_STATE_ENTITIES:
        _fail("state", "entities exceed 64 entries")
    for entity in entities:
        if not isinstance(entity, dict):
            _fail("state", "entity must be an object")
        if not isinstance(entity.get("id"), str):
            _fail("state", "entity id must be a string")
        if entity.get("kind") not in ("folder", "group"):
            _fail("state", "entity kind must be folder or group")
        if not isinstance(entity.get("label"), str):
            _fail("state", "entity label must be a string")
        if len(entity["label"]) > 80:
            _fail("state", "entity label exceeds 80 characters")
        for field in ("memberPeerUuids", "memberConversationUuids"):
            members = entity.get(field, [])
            if not isinstance(members, list) or any(
                not isinstance(item, str) for item in members
            ):
                _fail("state", "entity member lists must be string arrays")
        avatar = entity.get("avatarUri", None)
        if avatar is not None and not isinstance(avatar, str):
            _fail("state", "entity avatarUri must be null or a string")
        created_at_ms = entity.get("createdAtMs")
        if isinstance(created_at_ms, bool) or not isinstance(created_at_ms, int):
            _fail("state", "entity createdAtMs must be an integer")
    for field in (
        "archivedByPeer",
        "mutedByPeer",
        "archivedByConversation",
        "mutedByConversation",
    ):
        flags = state.get(field, {})
        if not isinstance(flags, dict) or any(
            not isinstance(key, str) or not isinstance(value, bool)
            for key, value in flags.items()
        ):
            _fail("state", f"{field} must map UUID strings to booleans")
    require_created_at(state.get("clientUpdatedAt"), "state")


# ------------------------------------------------------------------- building


def _wrap_entry(
    *,
    owner_user_uuid: str,
    key_epoch_id: str,
    revision: int,
    device_uuid: str,
    device_key_id: str,
    signed_pre_key_dh_public: bytes,
    signed_pre_key_ml_kem_public: bytes,
    state_key: bytes,
    ephemeral_seed: bytes,
    encapsulation_m: bytes,
    salt: bytes,
    nonce: bytes,
) -> dict[str, Any]:
    aad = key_aad(
        owner_user_uuid=owner_user_uuid,
        key_epoch_id=key_epoch_id,
        revision=revision,
        recipient_device_uuid=device_uuid,
        recipient_device_key_id=device_key_id,
    )
    x25519_shared = primitives.x25519_shared_secret(ephemeral_seed, signed_pre_key_dh_public)
    ml_kem_shared, kem_ciphertext = primitives.ml_kem_768_encaps(
        signed_pre_key_ml_kem_public, encapsulation_m
    )
    wrapping_key = wrap_key(
        x25519_shared=x25519_shared,
        ml_kem_shared=ml_kem_shared,
        salt=salt,
        aad=aad,
    )
    wrapped_state_key = primitives.xchacha20poly1305_encrypt(
        wrapping_key, nonce, aad.encode("utf-8"), state_key
    )
    return {
        "deviceUuid": device_uuid,
        "recipientDeviceKeyId": device_key_id,
        "ephemeralPublicKeyBase64Url": _b64u(
            primitives.x25519_public_key(ephemeral_seed)
        ),
        "kemCiphertextBase64Url": _b64u(kem_ciphertext),
        "saltBase64Url": _b64u(salt),
        "keyAead": {"name": AEAD_NAME, "nonceBase64Url": _b64u(nonce)},
        "wrappedStateKeyBase64Url": _b64u(wrapped_state_key),
        "wrap": {
            "keyAad": aad,
            "x25519SharedBase64Url": _b64u(x25519_shared),
            "mlKemSharedBase64Url": _b64u(ml_kem_shared),
            "wrapKeyHex": wrapping_key.hex(),
        },
    }


def build_recipients(
    *,
    owner_user_uuid: str,
    key_epoch_id: str,
    revision: int,
    state_key: bytes,
    devices: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Build `recipients[]` from per-device wrap material and sort it (§13).

    Each device item carries `deviceUuid`, `signedPreKeyDhPublic`,
    `signedPreKeyMlKemPublic`, `ephemeralSeed`, `encapsulationM`, `salt`,
    `nonce`.
    """

    if not devices:
        _fail("recipients_limit", "recipients must not be empty")
    if len(devices) > MAX_RECIPIENTS:
        _fail("recipients_limit", "recipients exceed 16 entries")
    entries = []
    seen_devices: set[str] = set()
    for device in devices:
        device_uuid = _lower_uuid(device["deviceUuid"])
        if device_uuid in seen_devices:
            _fail("recipients_duplicate", "duplicate deviceUuid")
        seen_devices.add(device_uuid)
        entries.append(
            _wrap_entry(
                owner_user_uuid=owner_user_uuid,
                key_epoch_id=key_epoch_id,
                revision=revision,
                device_uuid=device_uuid,
                device_key_id=recipient_device_key_id(
                    owner_user_uuid, device_uuid, key_epoch_id
                ),
                signed_pre_key_dh_public=device["signedPreKeyDhPublic"],
                signed_pre_key_ml_kem_public=device["signedPreKeyMlKemPublic"],
                state_key=state_key,
                ephemeral_seed=device["ephemeralSeed"],
                encapsulation_m=device["encapsulationM"],
                salt=device["salt"],
                nonce=device["nonce"],
            )
        )
    entries.sort(key=lambda entry: (entry["deviceUuid"], entry["recipientDeviceKeyId"]))
    return entries


def build_envelope(
    *,
    owner_user_uuid: str,
    key_epoch_id: str,
    revision: int,
    updated_at: str,
    recipients: list[dict[str, Any]],
    body_ciphertext: bytes,
    body_nonce: bytes,
    signing_ed25519_seed: bytes,
    signing_ml_dsa_seed: bytes,
    ml_dsa_rnd: bytes,
) -> dict[str, Any]:
    """Assemble and sign the organizer envelope; `recipients` stay as given."""

    _lower_uuid(owner_user_uuid)
    _lower_uuid(key_epoch_id)
    if _require_int(revision, "revision") < 1:
        _fail("revision", "revision must be at least 1")
    require_created_at(updated_at)
    if not MIN_BODY_CIPHER_BYTES <= len(body_ciphertext) <= MAX_BODY_CIPHER_BYTES:
        _fail("wire_limit", "body ciphertext is out of bounds")
    envelope: dict[str, Any] = {
        "version": 2,
        "cryptoSuite": CRYPTO_SUITE,
        "ownerUserUuid": owner_user_uuid,
        "keyEpochId": key_epoch_id,
        "revision": revision,
        "updatedAt": updated_at,
        "recipients": [
            {
                key: value
                for key, value in entry.items()
                if key in RECIPIENT_KEYS
            }
            for entry in recipients
        ],
        "ciphertextBase64Url": _b64u(body_ciphertext),
        "aead": {"name": AEAD_NAME, "nonceBase64Url": _b64u(body_nonce)},
        "senderSigningPublicKey": {
            "ed25519Base64Url": _b64u(primitives.ed25519_public_key(signing_ed25519_seed)),
            "mlDsa65Base64Url": _b64u(
                primitives.ml_dsa_65_keypair(signing_ml_dsa_seed)[0]
            ),
        },
    }
    envelope["senderSignature"] = {
        "ed25519Base64Url": _b64u(
            primitives.ed25519_sign(signing_ed25519_seed, signature_preimage(envelope))
        ),
        "mlDsa65Base64Url": _b64u(
            primitives.ml_dsa_65_sign(
                primitives.ml_dsa_65_keypair(signing_ml_dsa_seed)[1],
                signature_preimage(envelope),
                rnd=ml_dsa_rnd,
            )
        ),
    }
    return envelope


# -------------------------------------------------------------- wire parse


def _no_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            _fail("json", f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def _strict_json(text: str) -> Any:
    return json.loads(text, object_pairs_hook=_no_duplicate_keys)


def _require_exact_keys(value: dict[str, Any], allowed: tuple[str, ...], rule: str) -> None:
    if len(value) != len(allowed) or any(key not in allowed for key in value):
        _fail(rule, "unknown or missing fields")


def _decode_body_ciphertext(value: Any) -> bytes:
    if not isinstance(value, str):
        _fail("json", "ciphertextBase64Url must be a string")
    if value == "" or "=" in value or "+" in value or "/" in value:
        _fail("base64url", "body ciphertext must be unpadded base64url")
    try:
        decoded = ids.b64u_decode(value)
    except (ValueError, TypeError) as error:
        raise OrganizerError("base64url", "body ciphertext is not base64url") from error
    if _b64u(decoded) != value:
        _fail("base64url", "body ciphertext is not canonical base64url")
    if not MIN_BODY_CIPHER_BYTES <= len(decoded) <= MAX_BODY_CIPHER_BYTES:
        _fail("wire_limit", "body ciphertext is out of the 16 B..64 KiB range")
    return decoded


def _require_aead(value: Any) -> str:
    if not isinstance(value, dict):
        _fail("aead", "aead must be an object")
    _require_exact_keys(value, AEAD_KEYS, "aead")
    if value["name"] != AEAD_NAME:
        _fail("aead", f"aead.name must be {AEAD_NAME}")
    nonce = _decode_fixed(value["nonceBase64Url"], AEAD_NONCE_BYTES)
    return _b64u(nonce)


def _require_signature_object(
    value: Any, rule: str, ed25519_length: int, ml_dsa_length: int
) -> dict[str, str]:
    if not isinstance(value, dict):
        _fail(rule, "signature object must be an object")
    _require_exact_keys(value, SIGNATURE_KEYS, rule)
    ed25519 = _decode_fixed(value["ed25519Base64Url"], ed25519_length, rule)
    ml_dsa = _decode_fixed(value["mlDsa65Base64Url"], ml_dsa_length, rule)
    return {
        "ed25519Base64Url": _b64u(ed25519),
        "mlDsa65Base64Url": _b64u(ml_dsa),
    }


def validate_envelope(envelope: Any) -> dict[str, Any]:
    """Validate a JSON organizer envelope (§13); returns the parsed object."""

    if not isinstance(envelope, dict):
        _fail("json", "envelope must be an object")
    _require_exact_keys(envelope, ORGANIZER_KEYS, "field_set")
    if _require_int(envelope["version"], "version") != 2:
        _fail("version", "version must be 2")
    if envelope["cryptoSuite"] != CRYPTO_SUITE:
        _fail("crypto_suite", f'cryptoSuite must be "{CRYPTO_SUITE}"')

    owner = _lower_uuid(envelope["ownerUserUuid"])
    epoch = _lower_uuid(envelope["keyEpochId"])
    revision = _require_int(envelope["revision"], "revision")
    if revision < 1:
        _fail("revision", "revision must be at least 1")
    require_created_at(envelope["updatedAt"])

    recipients = envelope["recipients"]
    if not isinstance(recipients, list) or not recipients:
        _fail("recipients_limit", "recipients must be a non-empty array")
    if len(recipients) > MAX_RECIPIENTS:
        _fail("recipients_limit", "recipients exceed 16 entries")

    parsed_recipients = []
    seen_devices: set[str] = set()
    seen_key_ids: set[str] = set()
    order: list[tuple[str, str]] = []
    for entry in recipients:
        if not isinstance(entry, dict):
            _fail("json", "recipient must be an object")
        _require_exact_keys(entry, RECIPIENT_KEYS, "field_set")
        device_uuid = _lower_uuid(entry["deviceUuid"])
        device_key_id = _lower_uuid(entry["recipientDeviceKeyId"])
        if entry["recipientDeviceKeyId"] != device_key_id:
            _fail("uuid", "recipientDeviceKeyId must be lowercase canonical")
        expected_key_id = recipient_device_key_id(owner, device_uuid, epoch)
        if device_key_id != expected_key_id:
            _fail(
                "recipient_device_key_id",
                "recipientDeviceKeyId is not derived from device/epoch",
            )
        if device_uuid in seen_devices:
            _fail("recipients_duplicate", "duplicate deviceUuid")
        if device_key_id in seen_key_ids:
            _fail("recipients_duplicate", "duplicate recipientDeviceKeyId")
        seen_devices.add(device_uuid)
        seen_key_ids.add(device_key_id)
        order.append((device_uuid, device_key_id))

        ephemeral = _decode_fixed(
            entry["ephemeralPublicKeyBase64Url"], EPHEMERAL_PUBLIC_KEY_BYTES
        )
        kem_ciphertext = _decode_fixed(
            entry["kemCiphertextBase64Url"], KEM_CIPHERTEXT_BYTES
        )
        salt = _decode_fixed(entry["saltBase64Url"], SALT_BYTES)
        key_nonce = _require_aead(entry["keyAead"])
        wrapped_state_key = _decode_fixed(
            entry["wrappedStateKeyBase64Url"], WRAPPED_STATE_KEY_BYTES
        )
        parsed_recipients.append(
            {
                "deviceUuid": device_uuid,
                "recipientDeviceKeyId": device_key_id,
                "ephemeralPublicKeyBase64Url": _b64u(ephemeral),
                "kemCiphertextBase64Url": _b64u(kem_ciphertext),
                "saltBase64Url": _b64u(salt),
                "keyAeadNonceBase64Url": key_nonce,
                "wrappedStateKeyBase64Url": _b64u(wrapped_state_key),
            }
        )

    if order != sorted(order):
        _fail("recipients_order", "recipients are not sorted by (deviceUuid, key)")

    body_bytes = _decode_body_ciphertext(envelope["ciphertextBase64Url"])
    body_nonce = _require_aead(envelope["aead"])
    signing_public_key = _require_signature_object(
        envelope["senderSigningPublicKey"], "signature", 32, 1952
    )
    signature = _require_signature_object(
        envelope["senderSignature"], "signature", 64, 3309
    )

    return {
        "ownerUserUuid": owner,
        "keyEpochId": epoch,
        "revision": revision,
        "updatedAt": envelope["updatedAt"],
        "recipients": parsed_recipients,
        "ciphertextBase64Url": _b64u(body_bytes),
        "bodyNonceBase64Url": body_nonce,
        "senderSigningPublicKey": signing_public_key,
        "senderSignature": signature,
    }


def encode_wire(envelope: dict[str, Any]) -> str:
    """Validate and encode `fscporg2:` + base64url(canonical JSON)."""

    validate_envelope(envelope)
    inner = canonical.canonical_json(envelope)
    if len(inner) > MAX_INNER_BYTES:
        _fail("inner_limit", "inner JSON exceeds 220000 bytes")
    wire = WIRE_PREFIX + _b64u(inner)
    if len(wire) > MAX_WIRE_CHARS:
        _fail("wire_limit", "wire exceeds 300000 chars")
    return wire


def parse_wire(wire: Any) -> dict[str, Any]:
    """Parse and validate an exact `fscporg2:` wire."""

    if not isinstance(wire, str):
        _fail("prefix", "wire must be a string")
    if len(wire) > MAX_WIRE_CHARS:
        _fail("wire_limit", "wire exceeds 300000 chars")
    if not wire.startswith(WIRE_PREFIX):
        _fail("prefix", f"wire must start with {WIRE_PREFIX}")
    payload = wire[len(WIRE_PREFIX) :]
    try:
        inner = ids.b64u_decode(payload)
    except (ValueError, TypeError) as error:
        raise OrganizerError("base64url", "wire payload is not base64url") from error
    if _b64u(inner) != payload:
        _fail("base64url", "wire payload is not canonical base64url")
    if len(inner) > MAX_INNER_BYTES:
        _fail("inner_limit", "inner JSON exceeds 220000 bytes")
    try:
        text = inner.decode("utf-8")
    except UnicodeDecodeError as error:
        raise OrganizerError("json", "inner JSON is not UTF-8") from error
    envelope = _strict_json(text)
    if canonical.canonical_json(envelope).decode("utf-8") != text:
        _fail("json", "inner JSON is not canonical")
    return validate_envelope(envelope)


def verify_signature(envelope: dict[str, Any]) -> None:
    """Verify both `senderSignature` halves over the §8 preimage."""

    public_key = envelope["senderSigningPublicKey"]
    signature = envelope["senderSignature"]
    preimage = signature_preimage(envelope)
    if not primitives.ed25519_verify(
        ids.b64u_decode(public_key["ed25519Base64Url"]),
        preimage,
        ids.b64u_decode(signature["ed25519Base64Url"]),
    ):
        _fail("signature", "Ed25519 organizer signature failed")
    if not primitives.ml_dsa_65_verify(
        ids.b64u_decode(public_key["mlDsa65Base64Url"]),
        preimage,
        ids.b64u_decode(signature["mlDsa65Base64Url"]),
    ):
        _fail("signature", "ML-DSA-65 organizer signature failed")


def verify_wire(wire: str) -> dict[str, Any]:
    """Parse the wire and verify its hybrid signature."""

    parsed = parse_wire(wire)
    # Re-parse the signed object: `parse_wire` returns the normalized view.
    inner = ids.b64u_decode(wire[len(WIRE_PREFIX) :])
    verify_signature(_strict_json(inner.decode("utf-8")))
    return parsed
