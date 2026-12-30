"""FCS-2 DM envelope v2 (spec `documents/security/fscp_v2.md` §6 and §8).

Test-only reference: it builds and opens the exact §6.1 `MessageEnvelopeV2`
wire (`fscp2:<base64url(canonical JSON)>`), including the §6.2 padding, the
§6.3 body/recipient AAD lines, the §6.4 hybrid signature and the §7.8/§7.8a
recipient-set rules. Callers inject every secret, nonce and message key, so the
output is fully deterministic.

The module never links the Rust implementation.
"""

from __future__ import annotations

import copy
import datetime
import json
import re
import uuid
from typing import Any

import canonical
import device_bundle
import ids
import primitives
import ratchet

WIRE_PREFIX = "fscp2:"
CRYPTO_SUITE = "FCS-2"
AEAD_NAME = "xchacha20-poly1305"

BODY_AAD_DOMAIN = "flora.messaging.message.v2"
RECIPIENT_AAD_DOMAIN = "flora.messaging.recipient-key-envelope.v2"
ENVELOPE_SIGNATURE_DOMAIN = "flora.messaging.envelope-signature.v2"

PAD_FIELD_OVERHEAD_BYTES = 9
PAD_SMALL_STEP = 256
PAD_LARGE_STEP = 1024
PAD_SMALL_LIMIT = 4096

MAX_WIRE_CHARS = 300_000
MAX_INNER_BYTES = 220_000
MAX_TEXT_BYTES = 20 * 1024
MAX_RECIPIENTS = 32
MAX_ACTIVE_DEVICES_PER_EPOCH = 16
MIN_BODY_CIPHER_BYTES = 16
MAX_BODY_CIPHER_BYTES = 65_536
MAX_RECIPIENT_ENTRY_BYTES = 24 * 1024
MAX_COUNTER = 2**31 - 1

SESSION_ID_BYTES = 32
PUBLIC_KEY_BYTES = 32
ML_KEM_CIPHERTEXT_BYTES = 1088
WRAPPED_BODY_KEY_BYTES = 48
FRANK_TAG_BYTES = 32
ML_DSA_65_PUBLIC_KEY_BYTES = 1952
ML_DSA_65_SIGNATURE_BYTES = 3309

# Spec error codes (`messaging.e2e.wire.*` without the prefix).
CODE_MALFORMED_ENVELOPE = "malformed_envelope"
CODE_RECIPIENTS_INCOMPLETE = "recipients_incomplete"
CODE_RECIPIENTS_LIMIT_EXCEEDED = "recipients_limit_exceeded"
CODE_ENVELOPE_TOO_LARGE = "envelope_too_large"
CODE_MALFORMED_PLAINTEXT = "malformed_plaintext"

PLAINTEXT_KINDS = ("text", "voice", "image", "video")
PLAINTEXT_KEYS = (
    "blocks",
    "clientCreatedAt",
    "frankingKeyBase64Url",
    "replyTo",
    "type",
    "version",
)
REPLY_TO_KEYS = ("authorDisplayName", "messageUuid", "preview")
CREATED_AT_PATTERN = re.compile(
    r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$"
)


class EnvelopeError(ValueError):
    """Raised when an envelope cannot be built, opened or validated."""

    def __init__(self, code: str, detail: str) -> None:
        super().__init__(f"{code}: {detail}")
        self.code = code
        self.detail = detail


def _fail(code: str, detail: str) -> None:
    raise EnvelopeError(code, detail)


def _b64u(value: bytes) -> str:
    return ids.b64u(value)


def _lower_uuid(value: str) -> str:
    try:
        parsed = uuid.UUID(value)
    except ValueError as error:
        raise EnvelopeError(
            CODE_MALFORMED_ENVELOPE, f"invalid UUID {value!r}"
        ) from error
    if str(parsed) != value:
        _fail(CODE_MALFORMED_ENVELOPE, f"UUID must be lowercase canonical: {value!r}")
    return value


def _canonical_uuid_version(value: Any, version: int) -> bool:
    if not isinstance(value, str):
        return False
    try:
        parsed = uuid.UUID(value)
    except ValueError:
        return False
    return str(parsed) == value and parsed.version == version


def _valid_created_at(value: str) -> bool:
    if not CREATED_AT_PATTERN.match(value):
        return False
    try:
        datetime.datetime.strptime(value, "%Y-%m-%dT%H:%M:%S.%fZ")
    except ValueError:
        return False
    return True


def _require_plaintext_keys(
    obj: dict[str, Any], allowed: tuple[str, ...], detail: str
) -> None:
    for key in obj:
        if key not in allowed:
            _fail(CODE_MALFORMED_PLAINTEXT, detail)


def validate_message_plaintext_v2(plaintext: dict[str, Any]) -> None:
    """Mirror the §6.2 plaintext rules (`malformed_plaintext`)."""

    if not isinstance(plaintext, dict):
        _fail(CODE_MALFORMED_PLAINTEXT, "plaintext must be an object")
    _require_plaintext_keys(plaintext, PLAINTEXT_KEYS, "unknown plaintext field")
    for required in (
        "type",
        "version",
        "blocks",
        "clientCreatedAt",
        "frankingKeyBase64Url",
    ):
        if required not in plaintext:
            _fail(CODE_MALFORMED_PLAINTEXT, "missing required plaintext field")
    if plaintext["type"] != "blocks":
        _fail(CODE_MALFORMED_PLAINTEXT, "plaintext type must be blocks")
    if plaintext["version"] != 2:
        _fail(CODE_MALFORMED_PLAINTEXT, "plaintext version must be 2")
    created_at = plaintext["clientCreatedAt"]
    if not isinstance(created_at, str) or not _valid_created_at(created_at):
        _fail(CODE_MALFORMED_PLAINTEXT, "clientCreatedAt must be exact UTC")

    blocks = plaintext["blocks"]
    if not isinstance(blocks, list) or not blocks:
        _fail(CODE_MALFORMED_PLAINTEXT, "blocks must be a non-empty array")
    for block in blocks:
        if not isinstance(block, dict):
            _fail(CODE_MALFORMED_PLAINTEXT, "block must be an object")
        kind = block.get("kind")
        if kind not in PLAINTEXT_KINDS:
            _fail(CODE_MALFORMED_PLAINTEXT, "block kind is not accepted")
        if kind == "text":
            _require_plaintext_keys(block, ("body", "kind"), "unknown text block field")
            if not isinstance(block.get("body"), str):
                _fail(CODE_MALFORMED_PLAINTEXT, "text block requires a string body")
            continue
        _require_plaintext_keys(
            block, ("assetUuid", "encryption", "kind"), "unknown media block field"
        )
        asset_uuid = block.get("assetUuid")
        if not _canonical_uuid_version(asset_uuid, 4):
            _fail(CODE_MALFORMED_PLAINTEXT, "assetUuid must be a lowercase UUIDv4")
        if not isinstance(block.get("encryption"), dict):
            _fail(CODE_MALFORMED_PLAINTEXT, "media block requires an encryption object")

    if "replyTo" in plaintext:
        reply_to = plaintext["replyTo"]
        if not isinstance(reply_to, dict):
            _fail(CODE_MALFORMED_PLAINTEXT, "replyTo must be absent or an object")
        _require_plaintext_keys(reply_to, REPLY_TO_KEYS, "unknown replyTo field")
        message_uuid = reply_to.get("messageUuid")
        if not _canonical_uuid_version(message_uuid, 7):
            _fail(CODE_MALFORMED_PLAINTEXT, "replyTo.messageUuid must be UUIDv7")
        for field in ("authorDisplayName", "preview"):
            if not isinstance(reply_to.get(field), str):
                _fail(CODE_MALFORMED_PLAINTEXT, "replyTo field must be a string")

    frank_key = plaintext["frankingKeyBase64Url"]
    if frank_key is not None:
        if not isinstance(frank_key, str) or len(ids.b64u_decode(frank_key)) != 32:
            _fail(
                CODE_MALFORMED_PLAINTEXT,
                "frankingKeyBase64Url must be null or 32 bytes",
            )


def message_plaintext_negative_cases() -> list[dict[str, Any]]:
    """§6.2 negative table shared with the Rust validator test."""

    created_at = "2026-11-27T12:34:50.123Z"
    asset = "66666666-6666-4666-8666-666666666666"

    def case(label: str, plaintext: Any) -> dict[str, Any]:
        return {
            "label": label,
            "plaintext": plaintext,
            "expected": CODE_MALFORMED_PLAINTEXT,
        }

    base = {
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "hello"}],
        "clientCreatedAt": created_at,
        "frankingKeyBase64Url": None,
    }
    return [
        case("empty blocks", {**base, "blocks": []}),
        case(
            "unknown kind",
            {**base, "blocks": [{"kind": "sticker", "body": "hello"}]},
        ),
        case(
            "media without encryption",
            {**base, "blocks": [{"kind": "image", "assetUuid": asset}]},
        ),
        case(
            "media with body",
            {
                **base,
                "blocks": [
                    {
                        "kind": "voice",
                        "assetUuid": asset,
                        "encryption": {},
                        "body": "hello",
                    }
                ],
            },
        ),
        case("replyTo null", {**base, "replyTo": None}),
        case(
            "replyTo unknown field",
            {
                **base,
                "replyTo": {
                    "messageUuid": "0192f3a4-5b6c-7d8e-9f01-23456789abcd",
                    "authorDisplayName": "A",
                    "preview": "B",
                    "extra": 1,
                },
            },
        ),
        case("unknown root field", {**base, "extra": 1}),
        case("wrong version", {**base, "version": 1}),
        case(
            "non-canonical clientCreatedAt",
            {**base, "clientCreatedAt": "2026-11-27T12:34:50.12Z"},
        ),
        case("franking key wrong length", {**base, "frankingKeyBase64Url": "AAAA"}),
    ]


def padding_boundary_cases() -> list[dict[str, Any]]:
    """§6.2 boundary: withOverhead 4096 keeps step 256, 4097 uses 1024."""

    cases: list[dict[str, Any]] = []
    for total in (4087, 4088):
        text = '{"s":"' + ("x" * (total - 8)) + '"}'
        if len(text.encode("utf-8")) != total:
            raise AssertionError("padding boundary fixture length")
        padded = pad_plaintext_json_v2(text)
        cases.append(
            {
                "utf8Bytes": total,
                "jsonBase64Url": _b64u(text.encode("utf-8")),
                **padding_details(text),
                "paddedBase64Url": _b64u(padded.encode("utf-8")),
            }
        )
    return cases


# ---------------------------------------------------------------- §6.2 padding


def pad_plaintext_json_v2(json_text: str) -> str:
    """Insert the §6.2 `pad` field into compact JSON text."""

    if not json_text.endswith("}"):
        _fail(CODE_MALFORMED_ENVELOPE, "padPlaintextJsonV2 input must end with '}'")
    length = len(json_text.encode("utf-8"))
    overhead = length + PAD_FIELD_OVERHEAD_BYTES
    step = PAD_SMALL_STEP if overhead <= PAD_SMALL_LIMIT else PAD_LARGE_STEP
    bucket = ((overhead + step - 1) // step) * step
    pad_len = bucket - length - PAD_FIELD_OVERHEAD_BYTES
    padded = json_text[:-1] + ',"pad":"' + ("0" * pad_len) + '"}'
    if len(padded.encode("utf-8")) != bucket:
        _fail(CODE_MALFORMED_ENVELOPE, "padding did not reach the bucket length")
    return padded


def padding_details(json_text: str) -> dict[str, Any]:
    """Describe the §6.2 bucket of one plaintext JSON object."""

    length = len(json_text.encode("utf-8"))
    overhead = length + PAD_FIELD_OVERHEAD_BYTES
    step = PAD_SMALL_STEP if overhead <= PAD_SMALL_LIMIT else PAD_LARGE_STEP
    bucket = ((overhead + step - 1) // step) * step
    return {
        "utf8Bytes": length,
        "overheadBytes": overhead,
        "step": step,
        "bucketBytes": bucket,
        "padLength": bucket - length - PAD_FIELD_OVERHEAD_BYTES,
    }


def validate_padded_plaintext_json_v2(padded: str) -> str:
    """Return the unpadded JSON or raise; rejects non-canonical padding."""

    if not padded.endswith('"}'):
        _fail(CODE_MALFORMED_ENVELOPE, "padded plaintext must end with '\"}'")
    body = padded[:-2]
    marker = ',"pad":"'
    index = body.rfind(marker)
    if index < 0:
        _fail(CODE_MALFORMED_ENVELOPE, "padded plaintext has no pad field")
    unpadded = body[:index] + "}"
    pad_chars = body[index + len(marker) :]
    if any(char != "0" for char in pad_chars):
        _fail(CODE_MALFORMED_ENVELOPE, "pad value must be zero characters")
    try:
        parsed = json.loads(unpadded)
    except json.JSONDecodeError as error:
        raise EnvelopeError(
            CODE_MALFORMED_ENVELOPE, "unpadded plaintext is not JSON"
        ) from error
    if not isinstance(parsed, dict):
        _fail(CODE_MALFORMED_ENVELOPE, "plaintext root must be an object")
    if pad_plaintext_json_v2(unpadded) != padded:
        _fail(CODE_MALFORMED_ENVELOPE, "padding length is not canonical for the bucket")
    return unpadded


# ---------------------------------------------------------------- §6.3 AAD lines


def frank_field(tag: str | None) -> str:
    """`frank:<base64url>` or the literal `frank:-`."""

    return "frank:-" if tag is None else f"frank:{tag}"


def body_aad(
    *,
    conversation_uuid: str,
    key_epoch_id: str,
    message_uuid: str,
    message_key_id: str,
    sender_user_uuid: str,
    sender_device_uuid: str,
    created_at: str,
    frank_tag: str | None = None,
) -> str:
    fields = [
        BODY_AAD_DOMAIN,
        _lower_uuid(conversation_uuid),
        _lower_uuid(key_epoch_id),
        _lower_uuid(message_uuid),
        _lower_uuid(message_key_id),
        _lower_uuid(sender_user_uuid),
        _lower_uuid(sender_device_uuid),
        created_at,
        CRYPTO_SUITE,
        frank_field(frank_tag),
    ]
    return " | ".join(fields)


def recipient_aad(
    *,
    conversation_uuid: str,
    key_epoch_id: str,
    message_uuid: str,
    message_key_id: str,
    sender_user_uuid: str,
    sender_device_uuid: str,
    recipient_user_uuid: str,
    recipient_device_uuid: str,
    recipient_device_key_id: str,
    session_id: str,
    dh_public: str,
    pn: int,
    n: int,
    frank_tag: str | None = None,
) -> str:
    fields = [
        RECIPIENT_AAD_DOMAIN,
        _lower_uuid(conversation_uuid),
        _lower_uuid(key_epoch_id),
        _lower_uuid(message_uuid),
        _lower_uuid(message_key_id),
        _lower_uuid(sender_user_uuid),
        _lower_uuid(sender_device_uuid),
        _lower_uuid(recipient_user_uuid),
        _lower_uuid(recipient_device_uuid),
        _lower_uuid(recipient_device_key_id),
        session_id,
        dh_public,
        str(pn),
        str(n),
        frank_field(frank_tag),
    ]
    return " | ".join(fields)


def signature_preimage(canonical_envelope: bytes) -> bytes:
    return ENVELOPE_SIGNATURE_DOMAIN.encode("utf-8") + b" | " + canonical_envelope


# ------------------------------------------------------------ §6.4 signature


def hybrid_sign(
    ed25519_seed: bytes,
    ml_dsa_seed: bytes,
    ml_dsa_rnd: bytes,
    message: bytes,
) -> dict[str, str]:
    _, ml_dsa_secret = primitives.ml_dsa_65_keypair(ml_dsa_seed)
    return {
        "ed25519Base64Url": _b64u(primitives.ed25519_sign(ed25519_seed, message)),
        "mlDsa65Base64Url": _b64u(
            primitives.ml_dsa_65_sign(ml_dsa_secret, message, rnd=ml_dsa_rnd)
        ),
    }


def hybrid_verify(
    ed25519_public: bytes, ml_dsa_public: bytes, message: bytes, signature: dict[str, str]
) -> None:
    if not primitives.ed25519_verify(
        ed25519_public, message, ids.b64u_decode(signature["ed25519Base64Url"])
    ):
        _fail(CODE_MALFORMED_ENVELOPE, "Ed25519 envelope signature failed")
    if not primitives.ml_dsa_65_verify(
        ml_dsa_public, message, ids.b64u_decode(signature["mlDsa65Base64Url"])
    ):
        _fail(CODE_MALFORMED_ENVELOPE, "ML-DSA-65 envelope signature failed")


def sender_signing_public_key(
    ed25519_seed: bytes, ml_dsa_seed: bytes
) -> dict[str, str]:
    return {
        "ed25519Base64Url": _b64u(primitives.ed25519_public_key(ed25519_seed)),
        "mlDsa65Base64Url": _b64u(
            primitives.ml_dsa_65_keypair(ml_dsa_seed)[0]
        ),
    }


def _verify_active_bundle(bundle: dict[str, Any]) -> None:
    try:
        device_bundle.verify_active_bundle(bundle)
    except device_bundle.BundleError as error:
        _fail(CODE_MALFORMED_ENVELOPE, f"senderDeviceKeyBundle signature: {error}")


# ------------------------------------------------------ §6.1 handshake blocks


def build_handshake(
    *,
    session_id: str,
    recipient_device_key_id: str,
    recipient_signed_pre_key_id: str,
    recipient_one_time_pre_key_id: str | None,
    ephemeral_seed: bytes,
    kem_seed: bytes,
    encaps_random: bytes,
) -> dict[str, Any]:
    if len(ids.b64u_decode(session_id)) != SESSION_ID_BYTES:
        _fail(CODE_MALFORMED_ENVELOPE, "handshake sessionId must be 32 bytes")
    ephemeral_public = primitives.x25519_public_key(ephemeral_seed)
    kem_public, _ = primitives.ml_kem_768_keypair(kem_seed)
    _, ciphertext = primitives.ml_kem_768_encaps(kem_public, encaps_random)
    if len(ciphertext) != ML_KEM_CIPHERTEXT_BYTES:
        _fail(CODE_MALFORMED_ENVELOPE, "ML-KEM ciphertext length")
    return {
        "version": 2,
        "sessionIdBase64Url": session_id,
        "recipientDeviceKeyId": _lower_uuid(recipient_device_key_id),
        "recipientSignedPreKeyId": _lower_uuid(recipient_signed_pre_key_id),
        "recipientOneTimePreKeyId": (
            None
            if recipient_one_time_pre_key_id is None
            else _lower_uuid(recipient_one_time_pre_key_id)
        ),
        "ephemeralPublicKeyBase64Url": _b64u(ephemeral_public),
        "kemCiphertextBase64Url": _b64u(ciphertext),
    }


# ------------------------------------------------------- §7.8 recipient rules


def _device_map(devices: list[dict[str, str]]) -> dict[tuple[str, str], str]:
    mapping: dict[tuple[str, str], str] = {}
    for device in devices:
        key = (_lower_uuid(device["userUuid"]), _lower_uuid(device["deviceUuid"]))
        if key in mapping:
            _fail(CODE_MALFORMED_ENVELOPE, "duplicate device in policy snapshot")
        mapping[key] = _lower_uuid(device["deviceKeyId"])
    return mapping


def check_recipient_policy(
    policy: dict[str, Any], recipients: list[dict[str, str]]
) -> None:
    """Mirror the client-side §7.8/§7.8a structure and self-copy rules."""

    sender_user = _lower_uuid(policy["senderUserUuid"])
    sender_device = _lower_uuid(policy["senderDeviceUuid"])
    receiver_user = _lower_uuid(policy["receiverUserUuid"])
    sender_devices = _device_map(policy["senderDevices"])
    receiver_devices = _device_map(policy["receiverDevices"])
    other_epoch = _device_map(policy.get("senderOtherEpochDevices", []))

    if not recipients:
        _fail(CODE_MALFORMED_ENVELOPE, "recipients must not be empty")
    if len(recipients) > MAX_RECIPIENTS:
        _fail(CODE_RECIPIENTS_LIMIT_EXCEEDED, "recipients exceed 32 entries")

    seen: set[tuple[str, str]] = set()
    refs: list[tuple[str, str, str]] = []
    for entry in recipients:
        user = _lower_uuid(entry["userUuid"])
        device = _lower_uuid(entry["deviceUuid"])
        device_key_id = _lower_uuid(entry["deviceKeyId"])
        if user not in (sender_user, receiver_user):
            _fail(CODE_MALFORMED_ENVELOPE, "recipient userUuid is not a participant")
        key = (user, device)
        if key in seen:
            _fail(CODE_MALFORMED_ENVELOPE, "duplicate (userUuid, deviceUuid)")
        seen.add(key)
        refs.append((user, device, device_key_id))

    order = [(user, device) for user, device, _ in refs]
    if order != sorted(order):
        _fail(CODE_MALFORMED_ENVELOPE, "recipients are not sorted")

    if (sender_user, sender_device) not in sender_devices:
        _fail(CODE_RECIPIENTS_INCOMPLETE, "sending device is not active in this epoch")
    if len(sender_devices) > MAX_ACTIVE_DEVICES_PER_EPOCH:
        _fail(CODE_RECIPIENTS_LIMIT_EXCEEDED, "sender has more than 16 active devices")
    if len(receiver_devices) > MAX_ACTIVE_DEVICES_PER_EPOCH:
        _fail(
            CODE_RECIPIENTS_LIMIT_EXCEEDED,
            "receiver has more than 16 active devices",
        )
    if (len(sender_devices) - 1) + len(receiver_devices) > MAX_RECIPIENTS:
        _fail(CODE_RECIPIENTS_LIMIT_EXCEEDED, "self-copy budget exceeds 32 recipients")
    if other_epoch:
        _fail(
            CODE_RECIPIENTS_INCOMPLETE,
            "sender keeps an active device in another epoch",
        )

    for user, device, device_key_id in refs:
        if user == receiver_user:
            expected = receiver_devices.get((user, device))
            if expected is None or expected != device_key_id:
                _fail(
                    CODE_RECIPIENTS_INCOMPLETE,
                    f"receiver device {device} is not active in the current epoch",
                )
        else:
            expected = sender_devices.get((user, device))
            if expected is None or expected != device_key_id:
                _fail(
                    CODE_RECIPIENTS_INCOMPLETE,
                    f"sender device {device} is not active in the envelope epoch",
                )

    sender_included = {
        (user, device) for user, device, _ in refs if user == sender_user
    }
    receiver_included = {
        (user, device) for user, device, _ in refs if user == receiver_user
    }

    if sender_user == receiver_user:
        if receiver_included != set(receiver_devices) or sender_included != set(
            sender_devices
        ):
            _fail(CODE_RECIPIENTS_INCOMPLETE, "self-DM recipient set is incomplete")
        return

    if not receiver_included:
        _fail(CODE_MALFORMED_ENVELOPE, "receiver user is missing from recipients")
    if receiver_included != set(receiver_devices):
        _fail(CODE_RECIPIENTS_INCOMPLETE, "receiver recipient set is incomplete")
    other_sender_devices = set(sender_devices) - {(sender_user, sender_device)}
    if not other_sender_devices <= sender_included:
        _fail(CODE_RECIPIENTS_INCOMPLETE, "self-copy set is incomplete")
    if not sender_included <= set(sender_devices):
        _fail(CODE_RECIPIENTS_INCOMPLETE, "sender recipient is outside the epoch")


def self_copy_targets(
    policy: dict[str, Any],
) -> list[dict[str, str]]:
    """Other active devices of the sender in the envelope epoch."""

    sender_device = _lower_uuid(policy["senderDeviceUuid"])
    return [
        device
        for device in policy["senderDevices"]
        if _lower_uuid(device["deviceUuid"]) != sender_device
    ]


# --------------------------------------------------------------- envelope build


def build_envelope(
    *,
    conversation_uuid: str,
    message_uuid: str,
    message_key_id: str,
    key_epoch_id: str,
    sender_user_uuid: str,
    sender_device_uuid: str,
    created_at: str,
    plaintext: dict[str, Any],
    body_key: bytes,
    body_nonce: bytes,
    recipients: list[dict[str, Any]],
    sender_signing_ed25519_seed: bytes,
    sender_signing_ml_dsa_seed: bytes,
    sender_signing_ml_dsa_rnd: bytes,
    sender_device_key_bundle: dict[str, Any] | None,
    policy: dict[str, Any] | None = None,
    frank_tag: str | None = None,
) -> dict[str, Any]:
    """Build the exact §6 wire and the intermediate byte values."""

    if len(body_key) != 32:
        _fail(CODE_MALFORMED_ENVELOPE, "bodyKey must be 32 bytes")
    if len(body_nonce) != 24:
        _fail(CODE_MALFORMED_ENVELOPE, "body nonce must be 24 bytes")
    if frank_tag is not None and len(ids.b64u_decode(frank_tag)) != FRANK_TAG_BYTES:
        _fail(CODE_MALFORMED_ENVELOPE, "frank tag must be 32 bytes")
    for name, value in (
        ("conversationUuid", conversation_uuid),
        ("messageUuid", message_uuid),
        ("messageKeyId", message_key_id),
        ("keyEpochId", key_epoch_id),
        ("senderUserUuid", sender_user_uuid),
        ("senderDeviceUuid", sender_device_uuid),
    ):
        _lower_uuid(value)

    validate_message_plaintext_v2(plaintext)
    plaintext_json = json.dumps(plaintext, separators=(",", ":"), ensure_ascii=False)
    padded = pad_plaintext_json_v2(plaintext_json)
    padded_bytes = padded.encode("utf-8")
    if len(padded_bytes) > MAX_TEXT_BYTES:
        _fail(CODE_ENVELOPE_TOO_LARGE, "padded plaintext exceeds 20 KiB")
    body_aad_line = body_aad(
        conversation_uuid=conversation_uuid,
        key_epoch_id=key_epoch_id,
        message_uuid=message_uuid,
        message_key_id=message_key_id,
        sender_user_uuid=sender_user_uuid,
        sender_device_uuid=sender_device_uuid,
        created_at=created_at,
        frank_tag=frank_tag,
    )
    body_ciphertext = primitives.xchacha20poly1305_encrypt(
        body_key, body_nonce, body_aad_line.encode("utf-8"), padded_bytes
    )
    if not (
        MIN_BODY_CIPHER_BYTES
        <= len(body_ciphertext)
        <= MAX_BODY_CIPHER_BYTES
    ):
        _fail(CODE_ENVELOPE_TOO_LARGE, "body ciphertext exceeds 64 KiB")

    ordered = sorted(
        recipients,
        key=lambda item: (
            _lower_uuid(item["userUuid"]),
            _lower_uuid(item["deviceUuid"]),
        ),
    )

    entries: list[dict[str, Any]] = []
    recipient_details: list[dict[str, Any]] = []
    for item in ordered:
        user_uuid = _lower_uuid(item["userUuid"])
        device_uuid = _lower_uuid(item["deviceUuid"])
        device_key_id = _lower_uuid(item["recipientDeviceKeyId"])
        session_id = item["sessionIdBase64Url"]
        if len(ids.b64u_decode(session_id)) != SESSION_ID_BYTES:
            _fail(CODE_MALFORMED_ENVELOPE, "ratchet sessionId must be 32 bytes")
        dh_public = _b64u(primitives.x25519_public_key(item["dhSeed"]))
        if len(ids.b64u_decode(dh_public)) != PUBLIC_KEY_BYTES:
            _fail(CODE_MALFORMED_ENVELOPE, "ratchet dhPublic must be 32 bytes")
        chain_key = item["chainKey"]
        if len(chain_key) != 32:
            _fail(CODE_MALFORMED_ENVELOPE, "chain key must be 32 bytes")
        message_key, _ = ratchet.kdf_ck(chain_key)
        nonce = item["keyNonce"]
        if len(nonce) != 24:
            _fail(CODE_MALFORMED_ENVELOPE, "recipient key nonce must be 24 bytes")
        pn = int(item["pn"])
        n = int(item["n"])
        if not (0 <= pn <= MAX_COUNTER and 0 <= n <= MAX_COUNTER):
            _fail(CODE_MALFORMED_ENVELOPE, "ratchet counters out of range")
        handshake = item.get("handshake")
        if handshake is not None:
            if handshake["sessionIdBase64Url"] != session_id:
                _fail(
                    CODE_MALFORMED_ENVELOPE,
                    "handshake sessionId differs from ratchet header sessionId",
                )
            if handshake["recipientDeviceKeyId"] != device_key_id:
                _fail(
                    CODE_MALFORMED_ENVELOPE,
                    "handshake recipientDeviceKeyId differs from the recipient entry",
                )
        aad_line = recipient_aad(
            conversation_uuid=conversation_uuid,
            key_epoch_id=key_epoch_id,
            message_uuid=message_uuid,
            message_key_id=message_key_id,
            sender_user_uuid=sender_user_uuid,
            sender_device_uuid=sender_device_uuid,
            recipient_user_uuid=user_uuid,
            recipient_device_uuid=device_uuid,
            recipient_device_key_id=device_key_id,
            session_id=session_id,
            dh_public=dh_public,
            pn=pn,
            n=n,
            frank_tag=frank_tag,
        )
        wrapped = primitives.xchacha20poly1305_encrypt(
            message_key, nonce, aad_line.encode("utf-8"), body_key
        )
        if len(wrapped) != WRAPPED_BODY_KEY_BYTES:
            _fail(CODE_MALFORMED_ENVELOPE, "wrappedBodyKey must be 48 bytes")
        entry = {
            "userUuid": user_uuid,
            "deviceUuid": device_uuid,
            "recipientDeviceKeyId": device_key_id,
            "ratchetHeader": {
                "sessionIdBase64Url": session_id,
                "dhPublicBase64Url": dh_public,
                "pn": pn,
                "n": n,
            },
            "handshake": handshake,
            "keyAead": {
                "name": AEAD_NAME,
                "nonceBase64Url": _b64u(nonce),
            },
            "wrappedBodyKeyBase64Url": _b64u(wrapped),
        }
        entry_bytes = canonical.canonical_json(entry)
        if len(entry_bytes) > MAX_RECIPIENT_ENTRY_BYTES:
            _fail(CODE_ENVELOPE_TOO_LARGE, "recipient entry exceeds 24 KiB")
        entries.append(entry)
        recipient_details.append(
            {
                "userUuid": user_uuid,
                "deviceUuid": device_uuid,
                "recipientDeviceKeyId": device_key_id,
                "sessionIdBase64Url": session_id,
                "dhPublicBase64Url": dh_public,
                "pn": pn,
                "n": n,
                "messageKeyHex": message_key.hex(),
                "recipientAad": aad_line,
                "keyAeadNonceBase64Url": _b64u(nonce),
                "wrappedBodyKeyBase64Url": _b64u(wrapped),
                "canonicalEntryBytes": len(entry_bytes),
            }
        )

    has_handshake = any(entry["handshake"] is not None for entry in entries)
    if has_handshake and sender_device_key_bundle is None:
        _fail(CODE_MALFORMED_ENVELOPE, "handshake requires senderDeviceKeyBundle")
    if not has_handshake and sender_device_key_bundle is not None:
        _fail(
            CODE_MALFORMED_ENVELOPE,
            "senderDeviceKeyBundle must be null when every handshake is null",
        )
    if sender_device_key_bundle is not None:
        _verify_active_bundle(sender_device_key_bundle)
        if sender_device_key_bundle["oneTimePreKeys"] != []:
            _fail(CODE_MALFORMED_ENVELOPE, "envelope bundle must carry no one-time pre-keys")

    signing_public_key = sender_signing_public_key(
        sender_signing_ed25519_seed, sender_signing_ml_dsa_seed
    )
    envelope_without_signature: dict[str, Any] = {
        "version": 2,
        "cryptoSuite": CRYPTO_SUITE,
        "messageUuid": message_uuid,
        "conversationUuid": conversation_uuid,
        "keyEpochId": key_epoch_id,
        "senderUserUuid": sender_user_uuid,
        "senderDeviceUuid": sender_device_uuid,
        "messageKeyId": message_key_id,
        "createdAt": created_at,
        "recipients": entries,
        "senderDeviceKeyBundle": sender_device_key_bundle,
        "ciphertextBase64Url": _b64u(body_ciphertext),
        "aead": {
            "name": AEAD_NAME,
            "nonceBase64Url": _b64u(body_nonce),
        },
        "senderSigningPublicKey": signing_public_key,
        "frankTagBase64Url": frank_tag,
    }
    if sender_device_key_bundle is not None:
        if sender_device_key_bundle["userUuid"] != sender_user_uuid:
            _fail(CODE_MALFORMED_ENVELOPE, "bundle userUuid differs from the envelope")
        if sender_device_key_bundle["deviceUuid"] != sender_device_uuid:
            _fail(CODE_MALFORMED_ENVELOPE, "bundle deviceUuid differs from the envelope")
        if sender_device_key_bundle["keyEpochId"] != key_epoch_id:
            _fail(CODE_MALFORMED_ENVELOPE, "bundle keyEpochId differs from the envelope")
        if (
            sender_device_key_bundle["signingEd25519PublicKeyBase64Url"]
            != signing_public_key["ed25519Base64Url"]
            or sender_device_key_bundle["signingMlDsa65PublicKeyBase64Url"]
            != signing_public_key["mlDsa65Base64Url"]
        ):
            _fail(CODE_MALFORMED_ENVELOPE, "bundle signing keys differ from the envelope")

    canonical_without_signature = canonical.canonical_json(
        envelope_without_signature
    )
    preimage = signature_preimage(canonical_without_signature)
    signature = hybrid_sign(
        sender_signing_ed25519_seed,
        sender_signing_ml_dsa_seed,
        sender_signing_ml_dsa_rnd,
        preimage,
    )
    envelope = copy.deepcopy(envelope_without_signature)
    envelope["senderSignature"] = signature
    canonical_full = canonical.canonical_json(envelope)
    wire = WIRE_PREFIX + _b64u(canonical_full)

    if len(canonical_full) > MAX_INNER_BYTES:
        _fail(CODE_ENVELOPE_TOO_LARGE, "inner JSON exceeds 220000 bytes")
    if len(wire) > MAX_WIRE_CHARS:
        _fail(CODE_ENVELOPE_TOO_LARGE, "wire exceeds 300000 characters")

    if policy is not None:
        check_recipient_policy(
            policy,
            [
                {
                    "userUuid": entry["userUuid"],
                    "deviceUuid": entry["deviceUuid"],
                    "deviceKeyId": entry["recipientDeviceKeyId"],
                }
                for entry in entries
            ],
        )

    return {
        "envelope": envelope,
        "wire": wire,
        "canonicalWithoutSignature": canonical_without_signature,
        "canonicalFull": canonical_full,
        "signaturePreimage": preimage,
        "details": {
            "plaintextJson": plaintext_json,
            "paddedPlaintext": padded,
            "padding": padding_details(plaintext_json),
            "bodyAad": body_aad_line,
            "bodyAeadNonceBase64Url": _b64u(body_nonce),
            "bodyCiphertextBase64Url": _b64u(body_ciphertext),
            "bodyCiphertextBytes": len(body_ciphertext),
            "recipients": recipient_details,
            "innerJsonBytes": len(canonical_full),
            "wireChars": len(wire),
        },
    }


# ---------------------------------------------------------------- envelope open


def _recipient_entry(
    envelope: dict[str, Any], user_uuid: str, device_uuid: str
) -> dict[str, Any]:
    matches = [
        entry
        for entry in envelope["recipients"]
        if entry["userUuid"] == user_uuid and entry["deviceUuid"] == device_uuid
    ]
    if len(matches) != 1:
        _fail(CODE_MALFORMED_ENVELOPE, "recipient entry is missing or duplicated")
    return matches[0]


def open_envelope(
    envelope: dict[str, Any],
    *,
    user_uuid: str,
    device_uuid: str,
    message_key: bytes,
) -> dict[str, Any]:
    """Unwrap one recipient entry and decrypt the body; rejects AAD tampering."""

    entry = _recipient_entry(envelope, _lower_uuid(user_uuid), _lower_uuid(device_uuid))
    header = entry["ratchetHeader"]
    aad_line = recipient_aad(
        conversation_uuid=envelope["conversationUuid"],
        key_epoch_id=envelope["keyEpochId"],
        message_uuid=envelope["messageUuid"],
        message_key_id=envelope["messageKeyId"],
        sender_user_uuid=envelope["senderUserUuid"],
        sender_device_uuid=envelope["senderDeviceUuid"],
        recipient_user_uuid=entry["userUuid"],
        recipient_device_uuid=entry["deviceUuid"],
        recipient_device_key_id=entry["recipientDeviceKeyId"],
        session_id=header["sessionIdBase64Url"],
        dh_public=header["dhPublicBase64Url"],
        pn=header["pn"],
        n=header["n"],
        frank_tag=envelope["frankTagBase64Url"],
    )
    try:
        body_key = primitives.xchacha20poly1305_decrypt(
            message_key,
            ids.b64u_decode(entry["keyAead"]["nonceBase64Url"]),
            aad_line.encode("utf-8"),
            ids.b64u_decode(entry["wrappedBodyKeyBase64Url"]),
        )
    except Exception as error:  # libsodium raises CryptoError
        raise EnvelopeError(
            CODE_MALFORMED_ENVELOPE, "recipient key unwrap failed"
        ) from error
    if len(body_key) != 32:
        _fail(CODE_MALFORMED_ENVELOPE, "unwrapped body key must be 32 bytes")

    body_aad_line = body_aad(
        conversation_uuid=envelope["conversationUuid"],
        key_epoch_id=envelope["keyEpochId"],
        message_uuid=envelope["messageUuid"],
        message_key_id=envelope["messageKeyId"],
        sender_user_uuid=envelope["senderUserUuid"],
        sender_device_uuid=envelope["senderDeviceUuid"],
        created_at=envelope["createdAt"],
        frank_tag=envelope["frankTagBase64Url"],
    )
    try:
        padded = primitives.xchacha20poly1305_decrypt(
            body_key,
            ids.b64u_decode(envelope["aead"]["nonceBase64Url"]),
            body_aad_line.encode("utf-8"),
            ids.b64u_decode(envelope["ciphertextBase64Url"]),
        )
    except Exception as error:
        raise EnvelopeError(CODE_MALFORMED_ENVELOPE, "body decrypt failed") from error
    padded_text = padded.decode("utf-8")
    if len(padded) > MAX_TEXT_BYTES:
        _fail(CODE_ENVELOPE_TOO_LARGE, "padded plaintext exceeds 20 KiB")
    unpadded = validate_padded_plaintext_json_v2(padded_text)
    validate_message_plaintext_v2(json.loads(unpadded))
    return {
        "bodyKeyHex": body_key.hex(),
        "paddedPlaintext": padded_text,
        "plaintextJson": unpadded,
        "bodyAad": body_aad_line,
        "recipientAad": aad_line,
    }


# -------------------------------------------------------------- verify order


def verify_envelope(envelope: dict[str, Any]) -> None:
    """Mirror of the §6.4/§6.5 verify order for the structural surface."""

    if envelope.get("version") != 2:
        _fail(CODE_MALFORMED_ENVELOPE, "version must be 2")
    if envelope.get("cryptoSuite") != CRYPTO_SUITE:
        _fail(CODE_MALFORMED_ENVELOPE, "cryptoSuite must be FCS-2")
    for field in (
        "messageUuid",
        "conversationUuid",
        "keyEpochId",
        "senderUserUuid",
        "senderDeviceUuid",
        "messageKeyId",
    ):
        _lower_uuid(envelope[field])
    if len(ids.b64u_decode(envelope["ciphertextBase64Url"])) > MAX_BODY_CIPHER_BYTES:
        _fail(CODE_ENVELOPE_TOO_LARGE, "body ciphertext exceeds 64 KiB")
    if envelope["aead"]["name"] != AEAD_NAME:
        _fail(CODE_MALFORMED_ENVELOPE, "body aead name")
    if len(ids.b64u_decode(envelope["aead"]["nonceBase64Url"])) != 24:
        _fail(CODE_MALFORMED_ENVELOPE, "body nonce must be 24 bytes")

    entries = envelope["recipients"]
    if not 1 <= len(entries) <= MAX_RECIPIENTS:
        _fail(CODE_RECIPIENTS_LIMIT_EXCEEDED, "recipient count")
    handshakes = [entry["handshake"] for entry in entries]
    if any(handshake is not None for handshake in handshakes):
        if envelope["senderDeviceKeyBundle"] is None:
            _fail(CODE_MALFORMED_ENVELOPE, "handshake without senderDeviceKeyBundle")
        _verify_active_bundle(envelope["senderDeviceKeyBundle"])
        if envelope["senderDeviceKeyBundle"]["oneTimePreKeys"] != []:
            _fail(CODE_MALFORMED_ENVELOPE, "bundle oneTimePreKeys must be empty")
        if (
            envelope["senderDeviceKeyBundle"]["userUuid"]
            != envelope["senderUserUuid"]
            or envelope["senderDeviceKeyBundle"]["deviceUuid"]
            != envelope["senderDeviceUuid"]
            or envelope["senderDeviceKeyBundle"]["keyEpochId"]
            != envelope["keyEpochId"]
        ):
            _fail(CODE_MALFORMED_ENVELOPE, "bundle identity differs from the envelope")
        if (
            envelope["senderDeviceKeyBundle"]["signingEd25519PublicKeyBase64Url"]
            != envelope["senderSigningPublicKey"]["ed25519Base64Url"]
            or envelope["senderDeviceKeyBundle"]["signingMlDsa65PublicKeyBase64Url"]
            != envelope["senderSigningPublicKey"]["mlDsa65Base64Url"]
        ):
            _fail(CODE_MALFORMED_ENVELOPE, "bundle signing keys differ")
    else:
        if envelope["senderDeviceKeyBundle"] is not None:
            _fail(
                CODE_MALFORMED_ENVELOPE,
                "senderDeviceKeyBundle present without a handshake",
            )

    for entry in entries:
        header = entry["ratchetHeader"]
        if len(ids.b64u_decode(header["sessionIdBase64Url"])) != SESSION_ID_BYTES:
            _fail(CODE_MALFORMED_ENVELOPE, "sessionId must be 32 bytes")
        if len(ids.b64u_decode(header["dhPublicBase64Url"])) != PUBLIC_KEY_BYTES:
            _fail(CODE_MALFORMED_ENVELOPE, "dhPublic must be 32 bytes")
        if entry["keyAead"]["name"] != AEAD_NAME:
            _fail(CODE_MALFORMED_ENVELOPE, "keyAead name")
        if len(ids.b64u_decode(entry["keyAead"]["nonceBase64Url"])) != 24:
            _fail(CODE_MALFORMED_ENVELOPE, "keyAead nonce must be 24 bytes")
        if (
            len(ids.b64u_decode(entry["wrappedBodyKeyBase64Url"]))
            != WRAPPED_BODY_KEY_BYTES
        ):
            _fail(CODE_MALFORMED_ENVELOPE, "wrappedBodyKey must be 48 bytes")
        handshake = entry["handshake"]
        if handshake is not None:
            if handshake["version"] != 2:
                _fail(CODE_MALFORMED_ENVELOPE, "handshake version must be 2")
            if (
                handshake["sessionIdBase64Url"]
                != header["sessionIdBase64Url"]
            ):
                _fail(CODE_MALFORMED_ENVELOPE, "handshake sessionId mismatch")
            if (
                handshake["recipientDeviceKeyId"]
                != entry["recipientDeviceKeyId"]
            ):
                _fail(CODE_MALFORMED_ENVELOPE, "handshake device key id mismatch")
            if (
                len(ids.b64u_decode(handshake["ephemeralPublicKeyBase64Url"]))
                != PUBLIC_KEY_BYTES
            ):
                _fail(CODE_MALFORMED_ENVELOPE, "handshake ephemeral key length")
            if (
                len(ids.b64u_decode(handshake["kemCiphertextBase64Url"]))
                != ML_KEM_CIPHERTEXT_BYTES
            ):
                _fail(CODE_MALFORMED_ENVELOPE, "handshake KEM ciphertext length")
        entry_bytes = canonical.canonical_json(entry)
        if len(entry_bytes) > MAX_RECIPIENT_ENTRY_BYTES:
            _fail(CODE_ENVELOPE_TOO_LARGE, "recipient entry exceeds 24 KiB")

    ed25519_public = ids.b64u_decode(
        envelope["senderSigningPublicKey"]["ed25519Base64Url"]
    )
    ml_dsa_public = ids.b64u_decode(
        envelope["senderSigningPublicKey"]["mlDsa65Base64Url"]
    )
    if len(ed25519_public) != 32 or len(ml_dsa_public) != ML_DSA_65_PUBLIC_KEY_BYTES:
        _fail(CODE_MALFORMED_ENVELOPE, "sender signing public key length")
    if len(ids.b64u_decode(envelope["senderSignature"]["ed25519Base64Url"])) != 64:
        _fail(CODE_MALFORMED_ENVELOPE, "Ed25519 signature length")
    if (
        len(ids.b64u_decode(envelope["senderSignature"]["mlDsa65Base64Url"]))
        != ML_DSA_65_SIGNATURE_BYTES
    ):
        _fail(CODE_MALFORMED_ENVELOPE, "ML-DSA-65 signature length")

    without_signature = copy.deepcopy(envelope)
    without_signature.pop("senderSignature")
    preimage = signature_preimage(canonical.canonical_json(without_signature))
    hybrid_verify(ed25519_public, ml_dsa_public, preimage, envelope["senderSignature"])
