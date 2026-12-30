"""FCS-2 identifier derivation (spec §3.2, §4, §7.6, §8)."""

from __future__ import annotations

import base64
import hashlib
import uuid

FLORA_NAMESPACE_DNS_SCOPE = uuid.UUID("6ba7b810-9dad-11d1-80b4-00c04fd430c8")


class FscpIdError(ValueError):
    """Raised when an identifier input is not in the canonical FCS-2 form."""


def b64u(value: bytes) -> str:
    return base64.urlsafe_b64encode(value).decode("ascii").rstrip("=")


def b64u_decode(value: str) -> bytes:
    padding = "=" * ((4 - len(value) % 4) % 4)
    return base64.urlsafe_b64decode(value + padding)


def lp(value: str | bytes) -> bytes:
    """u16 big-endian length prefix + bytes (spec §4)."""

    raw = value.encode("utf-8") if isinstance(value, str) else value
    if len(raw) > 0xFFFF:
        raise FscpIdError("lp() input exceeds u16 length")
    return len(raw).to_bytes(2, "big") + raw


def sha256(value: bytes) -> bytes:
    return hashlib.sha256(value).digest()


def sha512(value: bytes) -> bytes:
    return hashlib.sha512(value).digest()


def _lower_uuid(value: str) -> str:
    try:
        parsed = uuid.UUID(value)
    except ValueError as error:
        raise FscpIdError(f"invalid UUID: {value!r}") from error
    if str(parsed) != value:
        raise FscpIdError(f"UUID must be lowercase canonical form: {value!r}")
    return value


def device_key_id(user_uuid: str, device_uuid: str, key_epoch_id: str) -> str:
    preimage = "flora.fscp.v2.device-key|" + "|".join(
        (_lower_uuid(user_uuid), _lower_uuid(device_uuid), _lower_uuid(key_epoch_id))
    )
    return str(uuid.uuid5(FLORA_NAMESPACE_DNS_SCOPE, preimage))


def conversation_uuid_dm(user_uuid_a: str, user_uuid_b: str) -> str:
    first = _lower_uuid(user_uuid_a)
    second = _lower_uuid(user_uuid_b)
    low, high = sorted((first, second))
    return str(uuid.uuid5(FLORA_NAMESPACE_DNS_SCOPE, f"{low}|{high}|fscp-dm-v1"))


def session_id(transcript: bytes) -> str:
    if len(transcript) != 32:
        raise FscpIdError("PQXDH transcript must be 32 bytes")
    return b64u(sha256(b"flora.fscp.v2.session-id" + transcript))
