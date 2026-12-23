"""FCS-2 key backup, recovery and unlock-complete v2 (spec §10.1–§10.3, §8).

Pinned bytes:

- KDF input: backup passphrase is exact UTF-8 (no Unicode normalization, never
  the account password); recovery phrase is trim → lowercase → NFC → collapse
  whitespace, then UTF-8. Domain separation lives in the AAD line, not in a KDF
  prefix.
- AAD: literal ``" | "`` separators and the ``kdf.*`` / ``aead.name`` fields.
- Canonical plaintext ``{primaryKeyEpochId, keyEpochs}`` and
  `epochSetHashBase64Url` over `flora.epoch-set-commitment.v2`.
- `unlock-complete.v2` pipe payload, both hashes and both-half signatures.
"""

from __future__ import annotations

import re
import unicodedata
import uuid
from typing import Any

import canonical
import ids
import primitives

BACKUP_AAD_DOMAIN = "flora.messaging.key-backup.v2"
RECOVERY_AAD_DOMAIN = "flora.messaging.recovery-backup.v2"
UNLOCK_DOMAIN = "flora.messaging.unlock-complete.v2"
EPOCH_SET_SCHEMA = "flora.epoch-set-commitment.v2"
UNLOCK_KEYS_SCHEMA = "flora.unlock-identity-keys.v2"
WORDLIST_ID = "flora-recovery-en-v2"
WORDLIST_WORDS_COUNT = 24
AAD_SEPARATOR = " | "

KDF_NAME = "argon2id"
AEAD_NAME = "xchacha20-poly1305"
ARGON2_VERSION = 0x13
SALT_BYTES = 16
KDF_OUTPUT_BYTES = 32

BACKUP_KDF_MIN = {"memoryKiB": 65536, "iterations": 3, "parallelism": 1}
RECOVERY_KDF_MIN = {"memoryKiB": 65536, "iterations": 4, "parallelism": 1}

MAX_BACKUP_BYTES = 12 * 1024 * 1024
MAX_BACKUP_PLAINTEXT_BYTES = 8 * 1024 * 1024
MAX_BACKUP_EPOCH_BYTES = 4 * 1024 * 1024
MAX_SESSION_STATE_BYTES = 98304
MAX_SESSIONS_PER_EPOCH = 256
MAX_SKIPPED_KEYS = 512


class BackupError(ValueError):
    """Raised when a backup/recovery/unlock input violates §10."""


def _lower_uuid(value: str) -> str:
    try:
        parsed = uuid.UUID(value)
    except ValueError as error:
        raise BackupError(f"invalid UUID: {value!r}") from error
    if str(parsed) != value:
        raise BackupError(f"UUID must be lowercase canonical form: {value!r}")
    return value


def _require_int(value: Any, name: str) -> int:
    if not isinstance(value, int) or isinstance(value, bool) or value < 0:
        raise BackupError(f"{name} must be a non-negative integer")
    return value


# ---------------------------------------------------------------------------
# KDF input and metadata
# ---------------------------------------------------------------------------


def backup_kdf_input(passphrase: str) -> bytes:
    """`UTF8(backup passphrase)` — exact bytes, no normalization or prefix."""

    if not passphrase:
        raise BackupError("backup passphrase must not be empty")
    return passphrase.encode("utf-8")


def normalize_recovery_phrase(phrase: str) -> str:
    """trim → lowercase → NFC → collapse whitespace (spec §10.2)."""

    trimmed = phrase.strip()
    lowered = trimmed.lower()
    normalized = unicodedata.normalize("NFC", lowered)
    return " ".join(part for part in re.split(r"\s+", normalized) if part)


def recovery_kdf_input(phrase: str) -> bytes:
    return normalize_recovery_phrase(phrase).encode("utf-8")


def validate_kdf_metadata(kdf: dict[str, Any], *, recovery: bool) -> None:
    minimums = RECOVERY_KDF_MIN if recovery else BACKUP_KDF_MIN
    if kdf.get("name") != KDF_NAME:
        raise BackupError("kdf.name must be argon2id")
    for field, minimum in minimums.items():
        value = _require_int(kdf.get(field), f"kdf.{field}")
        if value < minimum:
            raise BackupError(f"kdf.{field} is below the v2 minimum")
    salt = ids.b64u_decode(kdf["saltBase64Url"])
    if len(salt) != SALT_BYTES:
        raise BackupError("Argon2id salt must be 16 bytes")


def validate_aead_metadata(aead: dict[str, Any]) -> None:
    if aead.get("name") != AEAD_NAME:
        raise BackupError("aead.name must be xchacha20-poly1305")
    nonce = ids.b64u_decode(aead["nonceBase64Url"])
    if len(nonce) != 24:
        raise BackupError("AEAD nonce must be 24 bytes")


def derive_backup_key(passphrase: str, kdf: dict[str, Any]) -> bytes:
    validate_kdf_metadata(kdf, recovery=False)
    return primitives.argon2id(
        backup_kdf_input(passphrase),
        ids.b64u_decode(kdf["saltBase64Url"]),
        KDF_OUTPUT_BYTES,
        kdf["iterations"],
        kdf["parallelism"],
        kdf["memoryKiB"],
    )


def derive_recovery_key(phrase: str, record: dict[str, Any]) -> bytes:
    validate_kdf_metadata(record["kdf"], recovery=True)
    validate_wordlist(record["wordlist"])
    return primitives.argon2id(
        recovery_kdf_input(phrase),
        ids.b64u_decode(record["kdf"]["saltBase64Url"]),
        KDF_OUTPUT_BYTES,
        record["kdf"]["iterations"],
        record["kdf"]["parallelism"],
        record["kdf"]["memoryKiB"],
    )


def validate_wordlist(wordlist: dict[str, Any]) -> None:
    if wordlist.get("id") != WORDLIST_ID:
        raise BackupError("wordlist.id must be flora-recovery-en-v2")
    if wordlist.get("wordsCount") != WORDLIST_WORDS_COUNT:
        raise BackupError("wordlist.wordsCount must be 24")


# ---------------------------------------------------------------------------
# AAD lines
# ---------------------------------------------------------------------------


def backup_aad(record: dict[str, Any]) -> str:
    kdf = record["kdf"]
    validate_kdf_metadata(kdf, recovery=False)
    validate_aead_metadata(record["aead"])
    fields = [
        BACKUP_AAD_DOMAIN,
        _lower_uuid(record["userUuid"]),
        str(_require_int(record["backupRevision"], "backupRevision")),
        _lower_uuid(record["backupKeyId"]),
        _lower_uuid(record["primaryKeyEpochId"]),
        str(_require_int(record["epochSetRevision"], "epochSetRevision")),
        record["epochSetHashBase64Url"],
        kdf["name"],
        str(kdf["memoryKiB"]),
        str(kdf["iterations"]),
        str(kdf["parallelism"]),
        kdf["saltBase64Url"],
        record["aead"]["name"],
    ]
    return AAD_SEPARATOR.join(fields)


def recovery_aad(record: dict[str, Any]) -> str:
    kdf = record["kdf"]
    validate_kdf_metadata(kdf, recovery=True)
    validate_aead_metadata(record["aead"])
    validate_wordlist(record["wordlist"])
    fields = [
        RECOVERY_AAD_DOMAIN,
        _lower_uuid(record["userUuid"]),
        str(_require_int(record["recoveryRevision"], "recoveryRevision")),
        _lower_uuid(record["recoveryKeyId"]),
        _lower_uuid(record["primaryKeyEpochId"]),
        str(_require_int(record["epochSetRevision"], "epochSetRevision")),
        record["epochSetHashBase64Url"],
        record["wordlist"]["id"],
        str(record["wordlist"]["wordsCount"]),
        kdf["name"],
        str(kdf["memoryKiB"]),
        str(kdf["iterations"]),
        str(kdf["parallelism"]),
        kdf["saltBase64Url"],
        record["aead"]["name"],
    ]
    return AAD_SEPARATOR.join(fields)


# ---------------------------------------------------------------------------
# Epoch set commitment
# ---------------------------------------------------------------------------


def epoch_set_commitment(
    primary_key_epoch_id: str, key_epochs: list[dict[str, Any]]
) -> dict[str, Any]:
    """`{schema, primaryKeyEpochId, keyEpochs:[…]}` sorted by `keyEpochId`."""

    _lower_uuid(primary_key_epoch_id)
    entries = []
    seen = set()
    for epoch in key_epochs:
        epoch_id = _lower_uuid(epoch["keyEpochId"])
        if epoch_id in seen:
            raise BackupError("epochSet commitment contains a duplicate keyEpochId")
        seen.add(epoch_id)
        entries.append(
            {
                "keyEpochId": epoch_id,
                "status": epoch["status"],
                "accountIdentityEd25519PublicKeyBase64Url": epoch[
                    "accountIdentityEd25519PublicKeyBase64Url"
                ],
                "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                    "accountIdentityMlDsa65PublicKeyBase64Url"
                ],
            }
        )
    entries.sort(key=lambda entry: entry["keyEpochId"])
    return {
        "schema": EPOCH_SET_SCHEMA,
        "primaryKeyEpochId": primary_key_epoch_id,
        "keyEpochs": entries,
    }


def epoch_set_hash(primary_key_epoch_id: str, key_epochs: list[dict[str, Any]]) -> str:
    commitment = epoch_set_commitment(primary_key_epoch_id, key_epochs)
    return ids.b64u(primitives.sha256(canonical.canonical_json(commitment)))


# ---------------------------------------------------------------------------
# Ratchet state / plaintext
# ---------------------------------------------------------------------------


def ratchet_state(
    *,
    session_id: str,
    initiator_device_uuid: str,
    initiator_key_epoch_id: str,
    responder_key_epoch_id: str,
    root_key: bytes,
    dh_self_private: bytes,
    dh_self_public: bytes,
    dh_peer_public: bytes | None,
    send_chain_key: bytes | None,
    recv_chain_key: bytes | None,
    send_n: int,
    recv_n: int,
    pn: int,
    skipped: list[dict[str, Any]],
) -> dict[str, Any]:
    if len(skipped) > MAX_SKIPPED_KEYS:
        raise BackupError("skipped keys exceed FSCP_V2_MAX_SKIPPED_KEYS")
    state = {
        "version": 2,
        "sessionIdBase64Url": session_id,
        "initiatorDeviceUuid": _lower_uuid(initiator_device_uuid),
        "initiatorKeyEpochId": _lower_uuid(initiator_key_epoch_id),
        "responderKeyEpochId": _lower_uuid(responder_key_epoch_id),
        "rootKey": ids.b64u(root_key),
        "dhSelfPrivate": ids.b64u(dh_self_private),
        "dhSelfPublic": ids.b64u(dh_self_public),
        "dhPeerPublic": ids.b64u(dh_peer_public) if dh_peer_public is not None else None,
        "sendChainKey": ids.b64u(send_chain_key) if send_chain_key is not None else None,
        "recvChainKey": ids.b64u(recv_chain_key) if recv_chain_key is not None else None,
        "sendN": send_n,
        "recvN": recv_n,
        "pn": pn,
        "skipped": [
            {
                "dhPublic": ids.b64u(item["dhPublic"]),
                "n": item["n"],
                "messageKey": ids.b64u(item["messageKey"]),
            }
            for item in skipped
        ],
    }
    return state


def session_entry(
    *,
    own_device_uuid: str,
    conversation_uuid: str,
    peer_user_uuid: str,
    peer_device_uuid: str,
    session_id: str,
    initiator_device_uuid: str,
    initiator_key_epoch_id: str,
    responder_key_epoch_id: str,
    state: dict[str, Any],
) -> dict[str, Any]:
    encoded = ids.b64u(canonical.canonical_json(state))
    if len(encoded) > MAX_SESSION_STATE_BYTES:
        raise BackupError("ratchetStateBase64Url exceeds FSCP_V2_MAX_SESSION_STATE_BYTES")
    return {
        "ownDeviceUuid": _lower_uuid(own_device_uuid),
        "conversationUuid": _lower_uuid(conversation_uuid),
        "peerUserUuid": _lower_uuid(peer_user_uuid),
        "peerDeviceUuid": _lower_uuid(peer_device_uuid),
        "sessionIdBase64Url": session_id,
        "initiatorDeviceUuid": _lower_uuid(initiator_device_uuid),
        "initiatorKeyEpochId": _lower_uuid(initiator_key_epoch_id),
        "responderKeyEpochId": _lower_uuid(responder_key_epoch_id),
        "ratchetStateBase64Url": encoded,
    }


def epoch_entry(
    *,
    key_epoch_id: str,
    status: str,
    root_key: bytes,
    account_identity_ed25519_private: bytes,
    account_identity_ml_dsa_private: bytes,
    account_identity_ed25519_public: bytes,
    account_identity_ml_dsa_public: bytes,
    sessions: list[dict[str, Any]],
) -> dict[str, Any]:
    if status not in ("active", "locked", "recovered", "retired"):
        raise BackupError("invalid key epoch status")
    if len(sessions) > MAX_SESSIONS_PER_EPOCH:
        raise BackupError("sessions/epoch exceed FSCP_V2_MAX_SESSIONS_PER_EPOCH")
    return {
        "keyEpochId": _lower_uuid(key_epoch_id),
        "status": status,
        "rootKeyBase64Url": ids.b64u(root_key),
        "accountIdentityEd25519PrivateKeyBase64Url": ids.b64u(
            account_identity_ed25519_private
        ),
        "accountIdentityMlDsa65PrivateKeyBase64Url": ids.b64u(
            account_identity_ml_dsa_private
        ),
        "accountIdentityEd25519PublicKeyBase64Url": ids.b64u(
            account_identity_ed25519_public
        ),
        "accountIdentityMlDsa65PublicKeyBase64Url": ids.b64u(
            account_identity_ml_dsa_public
        ),
        "conversationSessions": list(sessions),
    }


def backup_plaintext(
    *, primary_key_epoch_id: str, key_epochs: list[dict[str, Any]]
) -> dict[str, Any]:
    _lower_uuid(primary_key_epoch_id)
    ordered = sorted(key_epochs, key=lambda epoch: epoch["keyEpochId"])
    plaintext = {
        "primaryKeyEpochId": primary_key_epoch_id,
        "keyEpochs": ordered,
    }
    check_plaintext_limits(plaintext)
    return plaintext


def check_plaintext_limits(plaintext: dict[str, Any]) -> None:
    canonical_plaintext = canonical.canonical_json(plaintext)
    if len(canonical_plaintext) > MAX_BACKUP_PLAINTEXT_BYTES:
        raise BackupError("backup plaintext exceeds FSCP_V2_MAX_BACKUP_PLAINTEXT_BYTES")
    for epoch in plaintext["keyEpochs"]:
        if len(canonical.canonical_json(epoch)) > MAX_BACKUP_EPOCH_BYTES:
            raise BackupError("backup epoch exceeds FSCP_V2_MAX_BACKUP_EPOCH_BYTES")
        sessions = epoch["conversationSessions"]
        if len(sessions) > MAX_SESSIONS_PER_EPOCH:
            raise BackupError("sessions/epoch exceed FSCP_V2_MAX_SESSIONS_PER_EPOCH")
        for session in sessions:
            if len(session["ratchetStateBase64Url"]) > MAX_SESSION_STATE_BYTES:
                raise BackupError(
                    "ratchetStateBase64Url exceeds FSCP_V2_MAX_SESSION_STATE_BYTES"
                )


def build_backup_record(
    *,
    plaintext: dict[str, Any],
    user_uuid: str,
    backup_key_id: str,
    backup_revision: int,
    primary_key_epoch_id: str,
    epoch_set_revision: int,
    kdf: dict[str, Any],
    nonce: bytes,
    created_at: str,
    updated_at: str,
    backup_key: bytes,
) -> dict[str, Any]:
    canonical_plaintext = canonical.canonical_json(plaintext)
    commitment_epochs = [
        {
            "keyEpochId": epoch["keyEpochId"],
            "status": epoch["status"],
            "accountIdentityEd25519PublicKeyBase64Url": epoch[
                "accountIdentityEd25519PublicKeyBase64Url"
            ],
            "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                "accountIdentityMlDsa65PublicKeyBase64Url"
            ],
        }
        for epoch in plaintext["keyEpochs"]
    ]
    record = {
        "version": 2,
        "backupFormatVersion": 2,
        "backupRevision": backup_revision,
        "backupKeyId": _lower_uuid(backup_key_id),
        "userUuid": _lower_uuid(user_uuid),
        "primaryKeyEpochId": _lower_uuid(primary_key_epoch_id),
        "epochSetRevision": epoch_set_revision,
        "epochSetHashBase64Url": epoch_set_hash(primary_key_epoch_id, commitment_epochs),
        "kdf": dict(kdf),
        "aead": {"name": AEAD_NAME, "nonceBase64Url": ids.b64u(nonce)},
        "ciphertextBase64Url": "",
        "createdAt": created_at,
        "updatedAt": updated_at,
    }
    aad = backup_aad(record)
    ciphertext = primitives.xchacha20poly1305_encrypt(
        backup_key, nonce, aad.encode("utf-8"), canonical_plaintext
    )
    record["ciphertextBase64Url"] = ids.b64u(ciphertext)
    if len(canonical.canonical_json(record)) > MAX_BACKUP_BYTES:
        raise BackupError("backup record exceeds FSCP_V2_MAX_BACKUP_BYTES")
    return record


def build_recovery_record(
    *,
    plaintext: dict[str, Any],
    user_uuid: str,
    recovery_key_id: str,
    recovery_revision: int,
    primary_key_epoch_id: str,
    epoch_set_revision: int,
    kdf: dict[str, Any],
    wordlist: dict[str, Any],
    nonce: bytes,
    created_at: str,
    updated_at: str,
    recovery_key: bytes,
) -> dict[str, Any]:
    validate_wordlist(wordlist)
    commitment_epochs = [
        {
            "keyEpochId": epoch["keyEpochId"],
            "status": epoch["status"],
            "accountIdentityEd25519PublicKeyBase64Url": epoch[
                "accountIdentityEd25519PublicKeyBase64Url"
            ],
            "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                "accountIdentityMlDsa65PublicKeyBase64Url"
            ],
        }
        for epoch in plaintext["keyEpochs"]
    ]
    record = {
        "version": 2,
        "recoveryFormatVersion": 2,
        "recoveryRevision": recovery_revision,
        "recoveryKeyId": _lower_uuid(recovery_key_id),
        "userUuid": _lower_uuid(user_uuid),
        "primaryKeyEpochId": _lower_uuid(primary_key_epoch_id),
        "epochSetRevision": epoch_set_revision,
        "epochSetHashBase64Url": epoch_set_hash(primary_key_epoch_id, commitment_epochs),
        "wordlist": dict(wordlist),
        "kdf": dict(kdf),
        "aead": {"name": AEAD_NAME, "nonceBase64Url": ids.b64u(nonce)},
        "ciphertextBase64Url": "",
        "createdAt": created_at,
        "updatedAt": updated_at,
        "usedAt": None,
    }
    aad = recovery_aad(record)
    ciphertext = primitives.xchacha20poly1305_encrypt(
        recovery_key,
        nonce,
        aad.encode("utf-8"),
        canonical.canonical_json(plaintext),
    )
    record["ciphertextBase64Url"] = ids.b64u(ciphertext)
    if len(canonical.canonical_json(record)) > MAX_BACKUP_BYTES:
        raise BackupError("recovery record exceeds FSCP_V2_MAX_BACKUP_BYTES")
    return record


# ---------------------------------------------------------------------------
# unlock-complete.v2
# ---------------------------------------------------------------------------


def unlock_identity_keys(
    epochs: list[dict[str, Any]]
) -> list[dict[str, str]]:
    entries = [
        {
            "keyEpochId": _lower_uuid(epoch["keyEpochId"]),
            "epochAccountIdentityPublicKeyBase64Url": epoch[
                "accountIdentityEd25519PublicKeyBase64Url"
            ],
            "epochAccountIdentityMlDsa65PublicKeyBase64Url": epoch[
                "accountIdentityMlDsa65PublicKeyBase64Url"
            ],
        }
        for epoch in epochs
    ]
    entries.sort(key=lambda entry: entry["keyEpochId"])
    return entries


def unlock_identity_keys_hash(keys: list[dict[str, str]]) -> str:
    commitment = {"schema": UNLOCK_KEYS_SCHEMA, "keys": keys}
    return ids.b64u(primitives.sha256(canonical.canonical_json(commitment)))


def new_device_key_bundle_hash(bundle: dict[str, Any]) -> str:
    return ids.b64u(primitives.sha256(canonical.canonical_json(bundle)))


def unlock_payload(fields: dict[str, Any]) -> str:
    recovered = sorted(_lower_uuid(value) for value in fields["recoveredKeyEpochIds"])
    if len(set(recovered)) != len(recovered):
        raise BackupError("recoveredKeyEpochIds contains duplicates")
    parts = [
        UNLOCK_DOMAIN,
        _lower_uuid(fields["userUuid"]),
        _lower_uuid(fields["resetRequestId"]),
        _lower_uuid(fields["challengeId"]),
        _lower_uuid(fields["backupKeyId"]),
        str(_require_int(fields["backupRevision"], "backupRevision")),
        _lower_uuid(fields["primaryKeyEpochId"]),
        str(_require_int(fields["epochSetRevision"], "epochSetRevision")),
        fields["epochSetHashBase64Url"],
        ",".join(recovered),
        fields["epochIdentityPublicKeysHashBase64Url"],
        fields["newDeviceKeyBundleHashBase64Url"],
    ]
    return AAD_SEPARATOR.join(parts)


def sign_hybrid(
    *,
    ed25519_seed: bytes,
    ml_dsa_seed: bytes,
    ml_dsa_rnd: bytes,
    message: bytes,
) -> dict[str, str]:
    _, ml_dsa_secret = primitives.ml_dsa_65_keypair(ml_dsa_seed)
    return {
        "ed25519Base64Url": ids.b64u(primitives.ed25519_sign(ed25519_seed, message)),
        "mlDsa65Base64Url": ids.b64u(
            primitives.ml_dsa_65_sign(ml_dsa_secret, message, rnd=ml_dsa_rnd)
        ),
    }


def verify_hybrid(
    *,
    ed25519_public: bytes,
    ml_dsa_public: bytes,
    message: bytes,
    signature: dict[str, str],
) -> bool:
    return primitives.ed25519_verify(
        ed25519_public, message, ids.b64u_decode(signature["ed25519Base64Url"])
    ) and primitives.ml_dsa_65_verify(
        ml_dsa_public, message, ids.b64u_decode(signature["mlDsa65Base64Url"])
    )
