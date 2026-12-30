"""FCS-2 media v2 STREAM framing (spec §11).

`crypto_secretstream_xchacha20poly1305` with a per-file 32-byte key and 24-byte
header. Wire form: ``header(24) || chunk_1 || … || chunk_k``; every chunk is
``plaintext + 17`` bytes and the final chunk carries ``TAG_FINAL``.

Encrypted stream length::

    24 + size + 17 * max(1, ceil(size / 65536))

Per-kind caps apply to the **encrypted stream length** (revision 20).
"""

from __future__ import annotations

import ids
import secretstream

CHUNK_SIZE = 65536
HEADER_BYTES = secretstream.HEADER_BYTES
CHUNK_OVERHEAD = secretstream.ABYTES
KEY_BYTES = secretstream.KEY_BYTES
MIB = 1024 * 1024

KIND_CAPS = {
    "image": 5 * MIB,
    "voice": 14 * MIB,
    "video": 36 * MIB,
}

ALGORITHM = "xchacha20-poly1305-stream"
ENCRYPTION_VERSION = 2


class MediaError(ValueError):
    """Raised when a media encryption block or stream violates §11."""


def chunk_lengths(size: int) -> list[int]:
    """Plaintext length of each chunk; ``[0]`` for an empty file."""

    if size < 0:
        raise MediaError("media size must be non-negative")
    if size == 0:
        return [0]
    lengths = []
    remaining = size
    while remaining > 0:
        take = min(CHUNK_SIZE, remaining)
        lengths.append(take)
        remaining -= take
    return lengths


def chunk_count(size: int) -> int:
    return max(1, -(-size // CHUNK_SIZE))


def stream_length(size: int) -> int:
    """Encrypted stream length for a plaintext of ``size`` bytes."""

    if size < 0:
        raise MediaError("media size must be non-negative")
    return HEADER_BYTES + size + CHUNK_OVERHEAD * chunk_count(size)


def max_plaintext_size(cap: int) -> int:
    """Largest plaintext whose encrypted stream length fits ``cap``."""

    if cap < HEADER_BYTES + CHUNK_OVERHEAD:
        raise MediaError("media cap is below the empty stream length")
    low, high = 0, cap
    while low < high:
        middle = (low + high + 1) // 2
        if stream_length(middle) <= cap:
            low = middle
        else:
            high = middle - 1
    return low


def kind_limits() -> dict[str, dict[str, int]]:
    return {
        kind: {"cap": cap, "maxSize": max_plaintext_size(cap)}
        for kind, cap in KIND_CAPS.items()
    }


def encrypt_stream(key: bytes, header: bytes, plaintext: bytes) -> bytes:
    """Encrypt a complete file into the §11 wire form."""

    if len(key) != KEY_BYTES:
        raise MediaError("media key must be 32 bytes")
    if len(header) != HEADER_BYTES:
        raise MediaError("media header must be 24 bytes")
    state = secretstream.State.init(key, header)
    chunks = []
    lengths = chunk_lengths(len(plaintext))
    offset = 0
    for index, length in enumerate(lengths):
        chunk = plaintext[offset : offset + length]
        offset += length
        final = index == len(lengths) - 1
        chunks.append(
            secretstream.push_chunk(
                state,
                chunk,
                secretstream.TAG_FINAL if final else secretstream.TAG_MESSAGE,
            )
        )
    stream = header + b"".join(chunks)
    if len(stream) != stream_length(len(plaintext)):
        raise MediaError("media stream length does not match the formula")
    return stream


def decrypt_stream(key: bytes, stream: bytes, size: int) -> bytes:
    """Decrypt a wire stream for a declared plaintext ``size``.

    Chunk boundaries follow §11 (65536-byte chunks, short final chunk), so the
    declared size and the stream length must agree; the final tag is mandatory
    and trailing bytes are rejected.
    """

    if len(key) != KEY_BYTES:
        raise MediaError("media key must be 32 bytes")
    if len(stream) != stream_length(size):
        raise MediaError("media stream length does not match size")
    state = secretstream.State.init(key, stream[:HEADER_BYTES])
    offset = HEADER_BYTES
    plaintext = bytearray()
    lengths = chunk_lengths(size)
    for index, length in enumerate(lengths):
        final = index == len(lengths) - 1
        take = length + CHUNK_OVERHEAD
        message, tag = secretstream.pull_chunk(state, stream[offset : offset + take])
        offset += take
        if final:
            if tag != secretstream.TAG_FINAL:
                raise MediaError("media stream final chunk must carry TAG_FINAL")
        elif tag not in (secretstream.TAG_MESSAGE, secretstream.TAG_PUSH):
            raise MediaError(
                "media stream non-final chunk must carry TAG_MESSAGE or TAG_PUSH"
            )
        plaintext.extend(message)
    if len(plaintext) != size:
        raise MediaError("media size does not match the decrypted plaintext length")
    return bytes(plaintext)


def media_encryption_block(
    *,
    kind: str,
    key: bytes,
    header: bytes,
    size: int,
) -> dict:
    """The §11 `encryption` object (canonical JSON is the caller's step)."""

    if kind not in KIND_CAPS:
        raise MediaError(f"unknown media kind: {kind}")
    if len(key) != KEY_BYTES:
        raise MediaError("media key must be 32 bytes")
    if len(header) != HEADER_BYTES:
        raise MediaError("media header must be 24 bytes")
    if stream_length(size) > KIND_CAPS[kind]:
        raise MediaError(f"{kind} encrypted stream exceeds the per-kind cap")
    return {
        "version": ENCRYPTION_VERSION,
        "algorithm": ALGORITHM,
        "keyBase64Url": ids.b64u(key),
        "headerBase64Url": ids.b64u(header),
        "chunkSize": CHUNK_SIZE,
        "size": size,
    }


def validate_encryption_block(block: dict, kind: str) -> int:
    """Validate a §11 `encryption` object and return its plaintext size."""

    if kind not in KIND_CAPS:
        raise MediaError(f"unknown media kind: {kind}")
    if block.get("version") != ENCRYPTION_VERSION:
        raise MediaError("media encryption version must be 2")
    if block.get("algorithm") != ALGORITHM:
        raise MediaError("media encryption algorithm must be xchacha20-poly1305-stream")
    if block.get("chunkSize") != CHUNK_SIZE:
        raise MediaError("media chunkSize must be 65536")
    size = block.get("size")
    if not isinstance(size, int) or isinstance(size, bool) or size < 0:
        raise MediaError("media size must be a non-negative integer")
    key = ids.b64u_decode(block["keyBase64Url"])
    header = ids.b64u_decode(block["headerBase64Url"])
    if len(key) != KEY_BYTES:
        raise MediaError("media key must be 32 bytes")
    if len(header) != HEADER_BYTES:
        raise MediaError("media header must be 24 bytes")
    if stream_length(size) > KIND_CAPS[kind]:
        raise MediaError(f"{kind} encrypted stream exceeds the per-kind cap")
    return size


def stream_length_negative_cases() -> list[dict]:
    """Size/stream-length pairs that must violate §11."""

    return [
        {
            "label": "declared size longer than the stream",
            "kind": "image",
            "size": 100,
            "streamLength": stream_length(100) - 1,
        },
        {
            "label": "declared size shorter than the stream",
            "kind": "image",
            "size": 100,
            "streamLength": stream_length(100) + 1,
        },
        {
            "label": "chunk overhead omitted",
            "kind": "voice",
            "size": CHUNK_SIZE + 1,
            "streamLength": HEADER_BYTES + CHUNK_SIZE + 1,
        },
        {
            "label": "empty stream without the mandatory chunk",
            "kind": "video",
            "size": 0,
            "streamLength": HEADER_BYTES,
        },
    ]
