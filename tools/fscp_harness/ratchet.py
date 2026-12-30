"""Double Ratchet KDF helpers for FCS-2 (spec §5.1)."""

from __future__ import annotations

import primitives


def kdf_rk(root_key: bytes, dh_out: bytes) -> tuple[bytes, bytes]:
    """Return (RK', CK) per spec §5.1."""

    okm = primitives.hkdf_sha256(
        ikm=dh_out,
        salt=root_key,
        info=b"flora.fscp.v2.ratchet",
        length=64,
    )
    return okm[:32], okm[32:]


def kdf_ck(chain_key: bytes) -> tuple[bytes, bytes]:
    """Return (MK, CK') per spec §5.1."""

    message_key = primitives.hmac_sha256(chain_key, b"\x01")
    next_chain_key = primitives.hmac_sha256(chain_key, b"\x02")
    return message_key, next_chain_key


def derive_chain(
    chain_key: bytes, count: int
) -> tuple[list[bytes], bytes]:
    """Derive ``count`` message keys and return them with the final chain key."""

    message_keys: list[bytes] = []
    current = chain_key
    for _ in range(count):
        message_key, current = kdf_ck(current)
        message_keys.append(message_key)
    return message_keys, current
