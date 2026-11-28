"""FCS-2 safety number v2 (spec `documents/security/fscp_v2.md` §9).

Preimage (UTF-8, no BOM), identities ordered by Ed25519 public key memcmp and,
on a tie, by ML-DSA-65 public key memcmp:

    flora.fscp.v2.safety-number|<conversationUuid>|<userUuidLow>|<keyEpochIdLow>|
    <edLowB64u>|<mlDsaLowB64u>|<userUuidHigh>|<keyEpochIdHigh>|
    <edHighB64u>|<mlDsaHighB64u>

Output is lowercase hex SHA-512 (128 characters). The delimiter is a single
`|` with no surrounding spaces.
"""

from __future__ import annotations

import uuid
from typing import Any

import ids
import primitives

SAFETY_NUMBER_DOMAIN = "flora.fscp.v2.safety-number"
SAFETY_NUMBER_HEX_CHARS = 128


class SafetyNumberError(ValueError):
    """Raised when the safety-number inputs are not in the canonical form."""


def _lower_uuid(value: str) -> str:
    try:
        parsed = uuid.UUID(value)
    except ValueError as error:
        raise SafetyNumberError(f"invalid UUID: {value!r}") from error
    if str(parsed) != value:
        raise SafetyNumberError(f"UUID must be lowercase canonical form: {value!r}")
    return value


def _identity(entry: dict[str, Any]) -> tuple[str, str, bytes, bytes]:
    user_uuid = _lower_uuid(entry["userUuid"])
    key_epoch_id = _lower_uuid(entry["keyEpochId"])
    ed25519_public = entry["ed25519PublicKey"]
    ml_dsa_public = entry["mlDsa65PublicKey"]
    if not isinstance(ed25519_public, bytes) or len(ed25519_public) != 32:
        raise SafetyNumberError("Ed25519 public key must be 32 bytes")
    if not isinstance(ml_dsa_public, bytes) or len(ml_dsa_public) != 1952:
        raise SafetyNumberError("ML-DSA-65 public key must be 1952 bytes")
    return user_uuid, key_epoch_id, ed25519_public, ml_dsa_public


def safety_number_preimage(
    conversation_uuid: str, identities: list[dict[str, Any]]
) -> str:
    """Return the exact §9 preimage string."""

    if len(identities) != 2:
        raise SafetyNumberError("safety number takes exactly two identities")
    conversation_uuid = _lower_uuid(conversation_uuid)
    first = _identity(identities[0])
    second = _identity(identities[1])
    if first[2] == second[2] and first[3] == second[3]:
        raise SafetyNumberError(
            "safety number identities carry identical signing public keys"
        )
    ordered = sorted((first, second), key=lambda item: (item[2], item[3]))
    fields = [SAFETY_NUMBER_DOMAIN, conversation_uuid]
    for user_uuid, key_epoch_id, ed25519_public, ml_dsa_public in ordered:
        fields.append(user_uuid)
        fields.append(key_epoch_id)
        fields.append(ids.b64u(ed25519_public))
        fields.append(ids.b64u(ml_dsa_public))
    return "|".join(fields)


def safety_number_v2(
    conversation_uuid: str, identities: list[dict[str, Any]]
) -> dict[str, str]:
    """Return the preimage and the lowercase hex SHA-512 safety number."""

    preimage = safety_number_preimage(conversation_uuid, identities)
    digest = primitives.sha512(preimage.encode("utf-8")).hex()
    if len(digest) != SAFETY_NUMBER_HEX_CHARS:
        raise SafetyNumberError("SHA-512 hex output must be 128 characters")
    return {"preimage": preimage, "safetyNumber": digest}
