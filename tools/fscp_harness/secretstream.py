"""libsodium `crypto_secretstream_xchacha20poly1305` (spec §11).

Independent, deterministic reference for the media STREAM framing. The
construction is a byte-exact port of libsodium's
`crypto_secretstream/xchacha20poly1305` (header 24 B = HChaCha20 input 16 B ||
inonce 8 B; per chunk: ChaCha20 block 0 → Poly1305 key, block 1 → encrypted
service-byte block, blocks 2.. → message keystream; stored chunk = service
byte || ciphertext || 16-byte tag).

`self_test.py` cross-checks this module against libsodium both ways: streams
produced here are decrypted by PyNaCl's `secretstream_pull`, and streams
produced by PyNaCl's `secretstream_push` are decrypted here. Goldens therefore
pin deterministic bytes without relying on libsodium's random header.

Pure Python on purpose: the harness must not link the production Rust code, and
PyNaCl does not expose a header-controlled push.
"""

from __future__ import annotations

from dataclasses import dataclass

HEADER_BYTES = 24
KEY_BYTES = 32
TAG_BYTES = 16
ABYTES = 17
CHUNK_SIZE = 65536

TAG_MESSAGE = 0x00
TAG_PUSH = 0x01
TAG_REKEY = 0x02
TAG_FINAL = 0x03

_MASK32 = 0xFFFFFFFF
_CONSTANTS = (0x61707865, 0x3320646E, 0x79622D32, 0x6B206574)


class SecretStreamError(ValueError):
    """Raised when a stream header or chunk fails authentication or framing."""


def _rotl(value: int, count: int) -> int:
    return ((value << count) | (value >> (32 - count))) & _MASK32


def _quarter_round(state: list[int], a: int, b: int, c: int, d: int) -> None:
    state[a] = (state[a] + state[b]) & _MASK32
    state[d] ^= state[a]
    state[d] = _rotl(state[d], 16)
    state[c] = (state[c] + state[d]) & _MASK32
    state[b] ^= state[c]
    state[b] = _rotl(state[b], 12)
    state[a] = (state[a] + state[b]) & _MASK32
    state[d] ^= state[a]
    state[d] = _rotl(state[d], 8)
    state[c] = (state[c] + state[d]) & _MASK32
    state[b] ^= state[c]
    state[b] = _rotl(state[b], 7)


def _double_round(state: list[int]) -> None:
    _quarter_round(state, 0, 4, 8, 12)
    _quarter_round(state, 1, 5, 9, 13)
    _quarter_round(state, 2, 6, 10, 14)
    _quarter_round(state, 3, 7, 11, 15)
    _quarter_round(state, 0, 5, 10, 15)
    _quarter_round(state, 1, 6, 11, 12)
    _quarter_round(state, 2, 7, 8, 13)
    _quarter_round(state, 3, 4, 9, 14)


def _key_words(key: bytes) -> list[int]:
    if len(key) != KEY_BYTES:
        raise SecretStreamError("secretstream key must be 32 bytes")
    return [int.from_bytes(key[index : index + 4], "little") for index in range(0, 32, 4)]


def hchacha20(key: bytes, nonce: bytes) -> bytes:
    """HChaCha20 (XChaCha20 subkey derivation)."""

    if len(nonce) != 16:
        raise SecretStreamError("HChaCha20 input must be 16 bytes")
    state = list(_CONSTANTS) + _key_words(key)
    state += [
        int.from_bytes(nonce[index : index + 4], "little") for index in range(0, 16, 4)
    ]
    for _ in range(10):
        _double_round(state)
    out = b"".join(
        int(word).to_bytes(4, "little")
        for word in (state[0], state[1], state[2], state[3], state[12], state[13], state[14], state[15])
    )
    if len(out) != 32:
        raise SecretStreamError("HChaCha20 output must be 32 bytes")
    return out


def _chacha20_block(key: bytes, counter: int, nonce: bytes) -> bytes:
    if len(nonce) != 12:
        raise SecretStreamError("ChaCha20 nonce must be 12 bytes")
    initial = (
        list(_CONSTANTS)
        + _key_words(key)
        + [counter & _MASK32]
        + [int.from_bytes(nonce[index : index + 4], "little") for index in range(0, 12, 4)]
    )
    working = list(initial)
    for _ in range(10):
        _double_round(working)
    return b"".join(
        ((working[index] + initial[index]) & _MASK32).to_bytes(4, "little")
        for index in range(16)
    )


def chacha20_keystream(key: bytes, counter: int, nonce: bytes, length: int) -> bytes:
    """IETF ChaCha20 keystream starting at 32-bit block ``counter``."""

    if length < 0:
        raise SecretStreamError("keystream length must be non-negative")
    blocks = (length + 63) // 64
    out = b"".join(
        _chacha20_block(key, counter + index, nonce) for index in range(blocks)
    )
    return out[:length]


def _xor(left: bytes, right: bytes) -> bytes:
    return bytes(a ^ b for a, b in zip(left, right, strict=True))


def poly1305_mac(key: bytes, message: bytes) -> bytes:
    """RFC 8439 Poly1305 one-shot MAC (big-integer reference form)."""

    if len(key) != 32:
        raise SecretStreamError("Poly1305 key must be 32 bytes")
    r = int.from_bytes(key[:16], "little") & 0x0FFFFFFC0FFFFFFC0FFFFFFC0FFFFFFF
    s = int.from_bytes(key[16:], "little")
    modulus = (1 << 130) - 5
    accumulator = 0
    for offset in range(0, len(message), 16):
        block = message[offset : offset + 16]
        number = int.from_bytes(block + b"\x01", "little")
        accumulator = ((accumulator + number) * r) % modulus
    return ((accumulator + s) % (1 << 128)).to_bytes(16, "little")


def _pad16(length: int) -> bytes:
    return b"\x00" * ((-length) % 16)


def _ciphertext_pad(length: int) -> bytes:
    """libsodium pads the ciphertext with ``length % 16`` bytes, not to a block
    boundary (the source keeps the original expression and its comment)."""

    return b"\x00" * (length % 16)


def _le64(value: int) -> bytes:
    return value.to_bytes(8, "little")


@dataclass
class State:
    """Secretstream state: subkey, 8-byte inonce and 32-bit counter (starts at 1)."""

    key: bytes
    inonce: bytes
    counter: int = 1

    @classmethod
    def init(cls, key: bytes, header: bytes) -> "State":
        if len(header) != HEADER_BYTES:
            raise SecretStreamError("secretstream header must be 24 bytes")
        return cls(key=hchacha20(key, header[:16]), inonce=header[16:])

    def nonce(self) -> bytes:
        return self.counter.to_bytes(4, "little") + self.inonce

    def _advance(self, mac: bytes) -> None:
        self.inonce = _xor(self.inonce, mac[:8])
        self.counter = (self.counter + 1) & _MASK32


def push_chunk(state: State, message: bytes, tag: int, ad: bytes = b"") -> bytes:
    """Encrypt one chunk: ``serviceByte || ciphertext || tag``."""

    nonce = state.nonce()
    poly_key = chacha20_keystream(state.key, 0, nonce, 64)[:32]
    tag_block = bytes([tag]) + b"\x00" * 63
    encrypted_block = _xor(tag_block, chacha20_keystream(state.key, 1, nonce, 64))
    ciphertext = _xor(message, chacha20_keystream(state.key, 2, nonce, len(message)))
    mac_input = (
        ad
        + _pad16(len(ad))
        + encrypted_block
        + ciphertext
        + _ciphertext_pad(len(ciphertext))
        + _le64(len(ad))
        + _le64(64 + len(ciphertext))
    )
    mac = poly1305_mac(poly_key, mac_input)
    state._advance(mac)
    out = encrypted_block[:1] + ciphertext + mac
    if len(out) != len(message) + ABYTES:
        raise SecretStreamError("secretstream chunk length invariant")
    return out


def pull_chunk(state: State, chunk: bytes, ad: bytes = b"") -> tuple[bytes, int]:
    """Decrypt one chunk and return ``(message, tag)``."""

    if len(chunk) < ABYTES:
        raise SecretStreamError("secretstream chunk is shorter than ABYTES")
    nonce = state.nonce()
    poly_key = chacha20_keystream(state.key, 0, nonce, 64)[:32]
    service_byte = chunk[:1]
    ciphertext = chunk[1:-TAG_BYTES]
    stored_mac = chunk[-TAG_BYTES:]
    tag_keystream = chacha20_keystream(state.key, 1, nonce, 64)
    encrypted_block = service_byte + tag_keystream[1:]
    mac_input = (
        ad
        + _pad16(len(ad))
        + encrypted_block
        + ciphertext
        + _ciphertext_pad(len(ciphertext))
        + _le64(len(ad))
        + _le64(64 + len(ciphertext))
    )
    if poly1305_mac(poly_key, mac_input) != stored_mac:
        raise SecretStreamError("secretstream chunk authentication failed")
    tag = service_byte[0] ^ tag_keystream[0]
    message = _xor(ciphertext, chacha20_keystream(state.key, 2, nonce, len(ciphertext)))
    state._advance(stored_mac)
    return message, tag
