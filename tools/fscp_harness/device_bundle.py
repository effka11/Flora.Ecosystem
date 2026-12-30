"""FCS-2 UserDeviceKey v2 bundle builder/verifier for the test harness.

Spec: documents/security/fscp_v2.md §3.2 and §8.
"""

from __future__ import annotations

import copy
from typing import Any

import canonical
import ids
import primitives

DEVICE_KEY_BUNDLE_DOMAIN = "flora.fscp.v2.device-key-bundle"
ACCOUNT_DEVICE_BINDING_DOMAIN = "flora.fscp.v2.account-device-binding"


class BundleError(ValueError):
    """Raised when a bundle cannot be built or verified."""


def _b64u(value: bytes) -> str:
    return ids.b64u(value)


def bundle_preimage_object(bundle: dict[str, Any]) -> dict[str, Any]:
    """Return the signed object: no signatures, account identity public keys only."""

    preimage = copy.deepcopy(bundle)
    preimage.pop("deviceSignature", None)
    account_identity = preimage.get("accountIdentity")
    if account_identity is not None:
        account_identity = dict(account_identity)
        account_identity.pop("signature", None)
        preimage["accountIdentity"] = account_identity
    return preimage


def bundle_preimage(bundle: dict[str, Any]) -> bytes:
    return canonical.canonical_json(bundle_preimage_object(bundle))


def signature_preimage(domain: str, bundle: dict[str, Any]) -> bytes:
    return domain.encode("utf-8") + b" | " + bundle_preimage(bundle)


def _hybrid_signature(
    ed25519_seed: bytes,
    ml_dsa_seed: bytes,
    ml_dsa_rnd: bytes,
    preimage: bytes,
) -> dict[str, str]:
    _, ml_dsa_secret = primitives.ml_dsa_65_keypair(ml_dsa_seed)
    return {
        "ed25519Base64Url": _b64u(primitives.ed25519_sign(ed25519_seed, preimage)),
        "mlDsa65Base64Url": _b64u(
            primitives.ml_dsa_65_sign(ml_dsa_secret, preimage, rnd=ml_dsa_rnd)
        ),
    }


def build_active_bundle(
    *,
    user_uuid: str,
    device_uuid: str,
    key_epoch_id: str,
    account_identity_ed25519_seed: bytes,
    account_identity_ml_dsa_seed: bytes,
    device_signing_ed25519_seed: bytes,
    device_signing_ml_dsa_seed: bytes,
    identity_dh_seed: bytes,
    signed_pre_key_id: str,
    signed_pre_key_dh_seed: bytes,
    signed_pre_key_ml_kem_seed: bytes,
    one_time_pre_keys: list[dict[str, Any]],
    preview_key: dict[str, Any] | None,
    bundle_revision: int = 1,
    device_ml_dsa_rnd: bytes,
    account_ml_dsa_rnd: bytes,
) -> dict[str, Any]:
    """Build a signed active UserDeviceKey v2 bundle.

    ``one_time_pre_keys`` items: ``{preKeyId, dhSeed, mlKemSeed}``.
    ``preview_key``: ``None`` or ``{keyId, dhSeed, mlKemSeed}``.
    """

    device_key_id = ids.device_key_id(user_uuid, device_uuid, key_epoch_id)
    signed_pre_key_dh_public = primitives.x25519_public_key(signed_pre_key_dh_seed)
    signed_pre_key_ml_kem_public, _ = primitives.ml_kem_768_keypair(
        signed_pre_key_ml_kem_seed
    )

    opk_out: list[dict[str, str]] = []
    for item in one_time_pre_keys:
        dh_public = primitives.x25519_public_key(item["dhSeed"])
        ml_kem_public, _ = primitives.ml_kem_768_keypair(item["mlKemSeed"])
        opk_out.append(
            {
                "preKeyId": item["preKeyId"],
                "dhPublicKeyBase64Url": _b64u(dh_public),
                "mlKemPublicKeyBase64Url": _b64u(ml_kem_public),
            }
        )

    preview_out: dict[str, str] | None = None
    if preview_key is not None:
        preview_dh_public = primitives.x25519_public_key(preview_key["dhSeed"])
        preview_ml_kem_public, _ = primitives.ml_kem_768_keypair(
            preview_key["mlKemSeed"]
        )
        preview_out = {
            "keyId": preview_key["keyId"],
            "dhPublicKeyBase64Url": _b64u(preview_dh_public),
            "mlKemPublicKeyBase64Url": _b64u(preview_ml_kem_public),
        }

    bundle: dict[str, Any] = {
        "version": 2,
        "bundleRevision": bundle_revision,
        "deviceKeyId": device_key_id,
        "userUuid": user_uuid,
        "deviceUuid": device_uuid,
        "keyEpochId": key_epoch_id,
        "identityDhPublicKeyBase64Url": _b64u(
            primitives.x25519_public_key(identity_dh_seed)
        ),
        "signingEd25519PublicKeyBase64Url": _b64u(
            primitives.ed25519_public_key(device_signing_ed25519_seed)
        ),
        "signingMlDsa65PublicKeyBase64Url": _b64u(
            primitives.ml_dsa_65_keypair(device_signing_ml_dsa_seed)[0]
        ),
        "signedPreKeyId": signed_pre_key_id,
        "signedPreKeyDhPublicKeyBase64Url": _b64u(signed_pre_key_dh_public),
        "signedPreKeyMlKemPublicKeyBase64Url": _b64u(signed_pre_key_ml_kem_public),
        "oneTimePreKeys": opk_out,
        "previewKey": preview_out,
        "accountIdentity": {
            "ed25519PublicKeyBase64Url": _b64u(
                primitives.ed25519_public_key(account_identity_ed25519_seed)
            ),
            "mlDsa65PublicKeyBase64Url": _b64u(
                primitives.ml_dsa_65_keypair(account_identity_ml_dsa_seed)[0]
            ),
        },
    }

    device_preimage = signature_preimage(DEVICE_KEY_BUNDLE_DOMAIN, bundle)
    account_preimage = signature_preimage(ACCOUNT_DEVICE_BINDING_DOMAIN, bundle)
    bundle["deviceSignature"] = _hybrid_signature(
        device_signing_ed25519_seed,
        device_signing_ml_dsa_seed,
        device_ml_dsa_rnd,
        device_preimage,
    )
    bundle["accountIdentity"]["signature"] = _hybrid_signature(
        account_identity_ed25519_seed,
        account_identity_ml_dsa_seed,
        account_ml_dsa_rnd,
        account_preimage,
    )
    return bundle


def verify_active_bundle(
    bundle: dict[str, Any],
    *,
    expected_account_identity_ed25519_public: bytes | None = None,
    expected_account_identity_ml_dsa_public: bytes | None = None,
) -> None:
    """Verify both hybrid signatures and the account-identity binding."""

    for field in ("deviceSignature", "accountIdentity"):
        if field not in bundle:
            raise BundleError(f"active bundle is missing {field}")
    account_identity = bundle["accountIdentity"]
    if "signature" not in account_identity:
        raise BundleError("active bundle is missing accountIdentity.signature")

    device_preimage = signature_preimage(DEVICE_KEY_BUNDLE_DOMAIN, bundle)
    account_preimage = signature_preimage(ACCOUNT_DEVICE_BINDING_DOMAIN, bundle)

    device_ed_public = ids.b64u_decode(
        bundle["signingEd25519PublicKeyBase64Url"]
    )
    device_ml_dsa_public = ids.b64u_decode(
        bundle["signingMlDsa65PublicKeyBase64Url"]
    )
    account_ed_public = ids.b64u_decode(
        account_identity["ed25519PublicKeyBase64Url"]
    )
    account_ml_dsa_public = ids.b64u_decode(
        account_identity["mlDsa65PublicKeyBase64Url"]
    )

    device_signature = bundle["deviceSignature"]
    account_signature = account_identity["signature"]
    if not primitives.ed25519_verify(
        device_ed_public,
        device_preimage,
        ids.b64u_decode(device_signature["ed25519Base64Url"]),
    ):
        raise BundleError("deviceSignature ed25519 verification failed")
    if not primitives.ml_dsa_65_verify(
        device_ml_dsa_public,
        device_preimage,
        ids.b64u_decode(device_signature["mlDsa65Base64Url"]),
    ):
        raise BundleError("deviceSignature ML-DSA-65 verification failed")
    if not primitives.ed25519_verify(
        account_ed_public,
        account_preimage,
        ids.b64u_decode(account_signature["ed25519Base64Url"]),
    ):
        raise BundleError("accountIdentity.signature ed25519 verification failed")
    if not primitives.ml_dsa_65_verify(
        account_ml_dsa_public,
        account_preimage,
        ids.b64u_decode(account_signature["mlDsa65Base64Url"]),
    ):
        raise BundleError("accountIdentity.signature ML-DSA-65 verification failed")

    if (
        expected_account_identity_ed25519_public is not None
        and account_ed_public != expected_account_identity_ed25519_public
    ):
        raise BundleError("account identity Ed25519 key does not match the anchor")
    if (
        expected_account_identity_ml_dsa_public is not None
        and account_ml_dsa_public != expected_account_identity_ml_dsa_public
    ):
        raise BundleError("account identity ML-DSA key does not match the anchor")
