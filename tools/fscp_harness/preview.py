"""FCS-2 notification preview v2 (spec §14, §8).

Pinned bytes: the pad bucket algorithm (`{128, 256, 512, 768}` B), the compact
padded JSON (pad field appended before the closing `}` like §6.2), the AAD line,
the referenced-wire digest and the hybrid-signature preimage.

The installation-key wrap (`HKDF-SHA-256(salt, ss_x ‖ ss_mlkem, info=AAD)`) uses
a 32-byte output because the AEAD key is 32 bytes; the spec does not print `L`,
so the length is forced by the cipher, not chosen here.
"""

from __future__ import annotations

import json
import uuid
from typing import Any

import canonical
import ids
import primitives

PREVIEW_AAD_DOMAIN = "flora.notifications.message-preview.v2"
PREVIEW_SIGNATURE_DOMAIN = "flora.notifications.message-preview-signature.v2"
PAD_BUCKETS = (128, 256, 512, 768)
PAD_FIELD_OVERHEAD = 9
PAD_MARKER = ',"pad":"'
MAX_PREVIEW_CODE_POINTS = 120
PREVIEW_KINDS = ("text", "image", "voice", "video", "mixed")
WRAP_KEY_BYTES = 32
MAX_PREVIEW_WIRE_BYTES = 12 * 1024
MAX_PREVIEW_TTL_SECONDS = 24 * 60 * 60


class PreviewError(ValueError):
    """Raised when a preview plaintext, AAD or pad violates §14."""


def _lower_uuid(value: str) -> str:
    try:
        parsed = uuid.UUID(value)
    except ValueError as error:
        raise PreviewError(f"invalid UUID: {value!r}") from error
    if str(parsed) != value:
        raise PreviewError(f"UUID must be lowercase canonical form: {value!r}")
    return value


def preview_padding(preview: str, kind: str) -> dict[str, Any]:
    """Compute the §14 bucket and the compact padded JSON text."""

    if kind not in PREVIEW_KINDS:
        raise PreviewError("preview kind must be text/image/voice/video/mixed")
    if len(preview) > MAX_PREVIEW_CODE_POINTS:
        raise PreviewError("preview exceeds 120 Unicode code points")
    unpadded = canonical.canonical_json_str({"kind": kind, "preview": preview})
    utf8_length = len(unpadded.encode("utf-8"))
    with_overhead = utf8_length + PAD_FIELD_OVERHEAD
    if with_overhead > PAD_BUCKETS[-1]:
        raise PreviewError("preview with overhead exceeds the 768-byte bucket")
    bucket = next(value for value in PAD_BUCKETS if value >= with_overhead)
    pad_length = bucket - with_overhead
    padded = (
        unpadded[:-1]
        + PAD_MARKER
        + "0" * pad_length
        + '"}'
    )
    if len(padded.encode("utf-8")) != bucket:
        raise PreviewError("padded preview length must equal the bucket")
    return {
        "canonicalWithoutPad": unpadded,
        "utf8Length": utf8_length,
        "withOverhead": with_overhead,
        "bucket": bucket,
        "padLength": pad_length,
        "padded": padded,
    }


def validate_padded_preview(padded: str, preview: str, kind: str) -> None:
    expected = preview_padding(preview, kind)["padded"]
    if padded != expected:
        raise PreviewError("preview padding is not the canonical bucket form")


def parse_padded_preview(padded: str) -> tuple[str, str]:
    """Return ``(preview, kind)`` from a canonical padded preview text."""

    stripped = padded.removesuffix('"}')
    index = stripped.rfind(PAD_MARKER)
    if index < 0:
        raise PreviewError("preview plaintext has no pad field")
    pad = stripped[index + len(PAD_MARKER) :]
    if pad and set(pad) != {"0"}:
        raise PreviewError("preview pad must be a zero string")
    unpadded = stripped[:index] + "}"
    parsed = json.loads(unpadded)
    if canonical.canonical_json_str(parsed) != unpadded:
        raise PreviewError("preview without pad must be canonical JSON")
    if set(parsed) != {"kind", "preview"}:
        raise PreviewError("preview plaintext must contain only preview/kind/pad")
    validate_padded_preview(padded, parsed["preview"], parsed["kind"])
    return parsed["preview"], parsed["kind"]


def wire_sha256_base64url(wire: str) -> str:
    """`b64u(SHA-256(exact UTF-8 fscp2 wire))`."""

    if not wire.startswith("fscp2:"):
        raise PreviewError("referenced wire must start with fscp2:")
    return ids.b64u(primitives.sha256(wire.encode("utf-8")))


def preview_aad(record: dict[str, Any]) -> str:
    fields = [
        PREVIEW_AAD_DOMAIN,
        _lower_uuid(record["previewId"]),
        _lower_uuid(record["wireMessageUuid"]),
        record["wireSha256Base64Url"],
        _lower_uuid(record["conversationUuid"]),
        _lower_uuid(record["senderUserUuid"]),
        _lower_uuid(record["recipientUserUuid"]),
        _lower_uuid(record["recipientInstallationUuid"]),
        _lower_uuid(record["recipientPreviewKeyId"]),
        record["issuedAt"],
        record["expiresAt"],
    ]
    return " | ".join(fields)


def signature_preimage(envelope_without_signature: dict[str, Any]) -> bytes:
    """`UTF8(domain + " | " + canonicalJson(envelope without senderSignature))`."""

    canonical_envelope = canonical.canonical_json(envelope_without_signature)
    return (
        PREVIEW_SIGNATURE_DOMAIN.encode("utf-8")
        + b" | "
        + canonical_envelope
    )


def wrap_key(
    *, x25519_shared: bytes, ml_kem_shared: bytes, salt: bytes, aad: str
) -> bytes:
    """`HKDF-SHA-256(salt, ss_x25519 ‖ ss_mlkem, info=AAD, L=32)`."""

    if len(x25519_shared) != 32 or len(ml_kem_shared) != 32:
        raise PreviewError("preview shared secrets must be 32 bytes each")
    if len(salt) != 32:
        raise PreviewError("preview HKDF salt must be 32 bytes")
    return primitives.hkdf_sha256(
        ikm=x25519_shared + ml_kem_shared,
        salt=salt,
        info=aad.encode("utf-8"),
        length=WRAP_KEY_BYTES,
    )

