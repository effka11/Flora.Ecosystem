"""FCS-2 DeviceToDeviceRecoveryEnvelope v2 (spec §10.4, §8).

Pinned bytes: AAD line (sorted comma-joined epoch lists, no spaces), the
target/source preimage (canonical envelope without `sourceDeviceSignature`) and
the wrap key inputs (`ss_x25519 ‖ ss_mlkem`, 32-byte salt, `info=AAD`, L=32
because the AEAD key is 32 bytes).

G1/G2 accept only the single-envelope form (D67): `subsetCount == 1`,
`subsetIndex == 0`, `subsetKeyEpochIds == transferredKeyEpochIds`.
"""

from __future__ import annotations

import uuid
from typing import Any

import canonical
import ids
import primitives

D2D_AAD_DOMAIN = "flora.messaging.device-to-device-recovery.v2"
D2D_SIGNATURE_DOMAIN = "flora.messaging.device-to-device-recovery-signature.v2"
AEAD_NAME = "xchacha20-poly1305"
WRAP_KEY_BYTES = 32

MAX_D2D_ENVELOPE_BYTES = 4194304
MAX_D2D_EPOCH_PLAINTEXT_BYTES = 2097152
MAX_TRANSFERRED_EPOCHS = 64
MAX_STAGED_PLAINTEXT_BYTES = 8 * 1024 * 1024


class D2dError(ValueError):
    """Raised when a D2D envelope violates §10.4."""


def _lower_uuid(value: str) -> str:
    try:
        parsed = uuid.UUID(value)
    except ValueError as error:
        raise D2dError(f"invalid UUID: {value!r}") from error
    if str(parsed) != value:
        raise D2dError(f"UUID must be lowercase canonical form: {value!r}")
    return value


def epoch_ids(values: list[str], *, field: str) -> list[str]:
    """Lowercase, require sorted/unique, and cap at 64."""

    lowered = [_lower_uuid(value) for value in values]
    if len(lowered) > MAX_TRANSFERRED_EPOCHS:
        raise D2dError(f"{field} exceeds FCS2 D2D 64-epoch cap")
    if lowered != sorted(lowered):
        raise D2dError(f"{field} must be sorted")
    if len(set(lowered)) != len(lowered):
        raise D2dError(f"{field} must not contain duplicates")
    return lowered


def validate_epoch_lists(
    transferred: list[str], subset: list[str], subset_index: int, subset_count: int
) -> None:
    full = epoch_ids(transferred, field="transferredKeyEpochIds")
    part = epoch_ids(subset, field="subsetKeyEpochIds")
    if not full or not part:
        raise D2dError("D2D epoch lists must not be empty")
    if not set(part).issubset(set(full)):
        raise D2dError("subsetKeyEpochIds must be a subset of transferredKeyEpochIds")
    if not isinstance(subset_index, int) or isinstance(subset_index, bool) or subset_index < 0:
        raise D2dError("subsetIndex must be a non-negative integer")
    if not isinstance(subset_count, int) or isinstance(subset_count, bool) or subset_count < 1:
        raise D2dError("subsetCount must be a positive integer")
    if subset_index >= subset_count:
        raise D2dError("subsetIndex must be below subsetCount")
    if subset_count != 1 or subset_index != 0 or part != full:
        raise D2dError("G1/G2 accept only the single-envelope D2D form (D67)")


def d2d_aad(envelope: dict[str, Any]) -> str:
    validate_epoch_lists(
        envelope["transferredKeyEpochIds"],
        envelope["subsetKeyEpochIds"],
        envelope["subsetIndex"],
        envelope["subsetCount"],
    )
    fields = [
        D2D_AAD_DOMAIN,
        _lower_uuid(envelope["recoveryRequestId"]),
        _lower_uuid(envelope["userUuid"]),
        _lower_uuid(envelope["sourceDeviceUuid"]),
        _lower_uuid(envelope["targetDeviceUuid"]),
        _lower_uuid(envelope["targetDeviceKeyId"]),
        ",".join(epoch_ids(envelope["transferredKeyEpochIds"], field="transferredKeyEpochIds")),
        ",".join(epoch_ids(envelope["subsetKeyEpochIds"], field="subsetKeyEpochIds")),
        str(envelope["subsetIndex"]),
        str(envelope["subsetCount"]),
    ]
    return " | ".join(fields)


def signature_preimage(envelope_without_signature: dict[str, Any]) -> bytes:
    if envelope_without_signature.get("version") != 2:
        raise D2dError("D2D envelope version must be 2")
    return (
        D2D_SIGNATURE_DOMAIN.encode("utf-8")
        + b" | "
        + canonical.canonical_json(envelope_without_signature)
    )


def wrap_key(
    *, x25519_shared: bytes, ml_kem_shared: bytes, salt: bytes, aad: str
) -> bytes:
    if len(x25519_shared) != 32 or len(ml_kem_shared) != 32:
        raise D2dError("D2D shared secrets must be 32 bytes each")
    if len(salt) != 32:
        raise D2dError("D2D HKDF salt must be 32 bytes")
    return primitives.hkdf_sha256(
        ikm=x25519_shared + ml_kem_shared,
        salt=salt,
        info=aad.encode("utf-8"),
        length=WRAP_KEY_BYTES,
    )


def key_epoch_plaintext(key_epochs: list[dict[str, Any]]) -> dict[str, Any]:
    """`{keyEpochs:[…]}` sorted by `keyEpochId`; each epoch ≤ 2 MiB."""

    ordered = sorted(key_epochs, key=lambda epoch: _lower_uuid(epoch["keyEpochId"]))
    identifiers = [epoch["keyEpochId"] for epoch in ordered]
    if len(set(identifiers)) != len(identifiers):
        raise D2dError("D2D plaintext has duplicate keyEpochIds")
    for epoch in ordered:
        if len(canonical.canonical_json(epoch)) > MAX_D2D_EPOCH_PLAINTEXT_BYTES:
            raise D2dError("D2D epoch plaintext exceeds the 2 MiB cap")
    return {"keyEpochs": ordered}


def validate_plaintext_epoch_set(
    plaintext: dict[str, Any], subset_key_epoch_ids: list[str]
) -> None:
    """Target check: plaintext epoch ids are exactly `subsetKeyEpochIds`."""

    if set(plaintext) != {"keyEpochs"}:
        raise D2dError("D2D plaintext must contain only keyEpochs")
    actual = [epoch["keyEpochId"] for epoch in plaintext["keyEpochs"]]
    if actual != sorted(actual):
        raise D2dError("D2D plaintext keyEpochs must be sorted")
    if len(set(actual)) != len(actual):
        raise D2dError("D2D plaintext keyEpochs must not contain duplicates")
    if actual != epoch_ids(subset_key_epoch_ids, field="subsetKeyEpochIds"):
        raise D2dError("D2D plaintext epoch set does not equal subsetKeyEpochIds")


def envelope_size(envelope: dict[str, Any]) -> int:
    return len(canonical.canonical_json(envelope))


def validate_envelope_limits(envelope: dict[str, Any]) -> None:
    if envelope_size(envelope) > MAX_D2D_ENVELOPE_BYTES:
        raise D2dError("D2D envelope exceeds FSCP_V2_MAX_D2D_ENVELOPE_BYTES")
    transferred = envelope["transferredKeyEpochIds"]
    if len(transferred) > MAX_TRANSFERRED_EPOCHS:
        raise D2dError("transferredKeyEpochIds exceed the 64-epoch cap")
