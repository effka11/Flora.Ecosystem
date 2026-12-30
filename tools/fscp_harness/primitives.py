"""Pinned Python primitives used by the independent FCS-2 harness.

This module is test-only. It deliberately uses pure-Python PQ implementations
(kyber-py, dilithium-py) plus cryptography/PyNaCl for classical primitives and
never links Rust or the production FCS-2 code.
"""

from __future__ import annotations

import contextlib
import hashlib
import hmac
import os
from collections.abc import Iterator

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.asymmetric.x25519 import (
    X25519PrivateKey,
    X25519PublicKey,
)
from cryptography.hazmat.primitives.kdf.argon2 import Argon2id
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from dilithium_py.ml_dsa import ML_DSA_65
from kyber_py.ml_kem import ML_KEM_768
from nacl import bindings


class PrimitiveError(ValueError):
    """Raised when a primitive input or output is invalid."""


def _require_length(name: str, value: bytes, expected: int) -> None:
    if not isinstance(value, bytes) or len(value) != expected:
        raise PrimitiveError(f"{name} must be {expected} bytes")


@contextlib.contextmanager
def _fixed_random(module: object, value: bytes) -> Iterator[None]:
    """Temporarily replace a pure-Python library RNG with fixed bytes."""

    old = getattr(module, "random_bytes")
    expected = len(value)

    def fixed(count: int) -> bytes:
        if count != expected:
            raise PrimitiveError(f"fixed RNG expected {expected} bytes, got {count}")
        return value

    setattr(module, "random_bytes", fixed)
    try:
        yield
    finally:
        setattr(module, "random_bytes", old)


def secure_random(length: int) -> bytes:
    return os.urandom(length)


def sha256(value: bytes) -> bytes:
    return hashlib.sha256(value).digest()


def sha512(value: bytes) -> bytes:
    return hashlib.sha512(value).digest()


def hmac_sha256(key: bytes, value: bytes) -> bytes:
    return hmac.new(key, value, hashlib.sha256).digest()


def ed25519_public_key(seed: bytes) -> bytes:
    _require_length("Ed25519 seed", seed, 32)
    return Ed25519PrivateKey.from_private_bytes(seed).public_key().public_bytes_raw()


def ed25519_sign(seed: bytes, message: bytes) -> bytes:
    _require_length("Ed25519 seed", seed, 32)
    return Ed25519PrivateKey.from_private_bytes(seed).sign(message)


def ed25519_verify(public_key: bytes, message: bytes, signature: bytes) -> bool:
    _require_length("Ed25519 public key", public_key, 32)
    _require_length("Ed25519 signature", signature, 64)
    try:
        from cryptography.hazmat.primitives.asymmetric.ed25519 import (
            Ed25519PublicKey,
        )

        Ed25519PublicKey.from_public_bytes(public_key).verify(signature, message)
        return True
    except InvalidSignature:
        return False


def x25519_public_key(seed: bytes) -> bytes:
    _require_length("X25519 seed", seed, 32)
    return X25519PrivateKey.from_private_bytes(seed).public_key().public_bytes_raw()


def x25519_shared_secret(seed: bytes, peer_public_key: bytes) -> bytes:
    _require_length("X25519 seed", seed, 32)
    _require_length("X25519 public key", peer_public_key, 32)
    try:
        shared = X25519PrivateKey.from_private_bytes(seed).exchange(
            X25519PublicKey.from_public_bytes(peer_public_key)
        )
    except ValueError as error:
        raise PrimitiveError(
            "X25519 shared secret is all-zero (low-order point)"
        ) from error
    if shared == b"\x00" * 32:
        raise PrimitiveError("X25519 shared secret is all-zero (low-order point)")
    return shared


def ml_kem_768_keypair(seed: bytes) -> tuple[bytes, bytes]:
    _require_length("ML-KEM-768 seed (d||z)", seed, 64)
    return ML_KEM_768.key_derive(seed)


def ml_kem_768_encaps(ek: bytes, m: bytes | None = None) -> tuple[bytes, bytes]:
    """Return (shared_secret, ciphertext); ``m`` fixes Encaps randomness for vectors."""

    _require_length("ML-KEM-768 encapsulation key", ek, 1184)
    if m is None:
        return ML_KEM_768.encaps(ek)
    _require_length("ML-KEM-768 Encaps m", m, 32)
    with _fixed_random(ML_KEM_768, m):
        return ML_KEM_768.encaps(ek)


def ml_kem_768_decaps(dk: bytes, ciphertext: bytes) -> bytes:
    _require_length("ML-KEM-768 decapsulation key", dk, 2400)
    _require_length("ML-KEM-768 ciphertext", ciphertext, 1088)
    return ML_KEM_768.decaps(dk, ciphertext)


def ml_dsa_65_keypair(seed: bytes) -> tuple[bytes, bytes]:
    _require_length("ML-DSA-65 seed", seed, 32)
    return ML_DSA_65.key_derive(seed)


def ml_dsa_65_public_key_from_secret(sk: bytes) -> bytes:
    _require_length("ML-DSA-65 signing key", sk, 4032)
    return ML_DSA_65.pk_from_sk(sk)


def ml_dsa_65_sign(
    sk: bytes, message: bytes, rnd: bytes | None = None, ctx: bytes = b""
) -> bytes:
    """Deterministic (rnd=None) or hedged (fixed rnd) FIPS 204 signature."""

    _require_length("ML-DSA-65 signing key", sk, 4032)
    if rnd is None:
        return ML_DSA_65.sign(sk, message, ctx=ctx, deterministic=True)
    _require_length("ML-DSA-65 rnd", rnd, 32)
    with _fixed_random(ML_DSA_65, rnd):
        return ML_DSA_65.sign(sk, message, ctx=ctx, deterministic=False)


def ml_dsa_65_verify(
    pk: bytes, message: bytes, signature: bytes, ctx: bytes = b""
) -> bool:
    _require_length("ML-DSA-65 public key", pk, 1952)
    _require_length("ML-DSA-65 signature", signature, 3309)
    return ML_DSA_65.verify(pk, message, signature, ctx=ctx)


def xchacha20poly1305_encrypt(
    key: bytes, nonce: bytes, aad: bytes, plaintext: bytes
) -> bytes:
    _require_length("XChaCha20-Poly1305 key", key, 32)
    _require_length("XChaCha20-Poly1305 nonce", nonce, 24)
    return bindings.crypto_aead_xchacha20poly1305_ietf_encrypt(
        plaintext, aad, nonce, key
    )


def xchacha20poly1305_decrypt(
    key: bytes, nonce: bytes, aad: bytes, ciphertext: bytes
) -> bytes:
    _require_length("XChaCha20-Poly1305 key", key, 32)
    _require_length("XChaCha20-Poly1305 nonce", nonce, 24)
    return bindings.crypto_aead_xchacha20poly1305_ietf_decrypt(
        ciphertext, aad, nonce, key
    )


def hkdf_sha256(ikm: bytes, salt: bytes, info: bytes, length: int = 32) -> bytes:
    return HKDF(
        algorithm=hashes.SHA256(),
        length=length,
        salt=salt,
        info=info,
    ).derive(ikm)


def argon2id(
    password: bytes,
    salt: bytes,
    length: int,
    iterations: int,
    lanes: int,
    memory_cost: int,
    ad: bytes | None = None,
    secret: bytes | None = None,
) -> bytes:
    return Argon2id(
        salt=salt,
        length=length,
        iterations=iterations,
        lanes=lanes,
        memory_cost=memory_cost,
        ad=ad,
        secret=secret,
    ).derive(password)
