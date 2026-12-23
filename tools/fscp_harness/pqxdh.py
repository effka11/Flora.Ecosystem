"""PQXDH handshake derivation for FCS-2 (spec §4).

The harness derives both sides from fixed test seeds and asserts that they agree.
It is a test-only reference, not a production client.
"""

from __future__ import annotations

from typing import Any

import ids
import primitives


def build_transcript(
    *,
    sender_user_uuid: str,
    sender_device_uuid: str,
    recipient_user_uuid: str,
    recipient_device_uuid: str,
    initiator_identity_dh_public: bytes,
    responder_identity_dh_public: bytes,
    initiator_ephemeral_public: bytes,
    responder_signed_pre_key_dh_public: bytes,
    responder_one_time_pre_key_dh_public: bytes | None,
    kem_public_key: bytes,
    kem_ciphertext: bytes,
    signed_pre_key_id: str,
    one_time_pre_key_id: str | None,
) -> bytes:
    preimage = b"flora.fscp.v2.pqxdh"
    for value in (
        sender_user_uuid,
        sender_device_uuid,
        recipient_user_uuid,
        recipient_device_uuid,
    ):
        preimage += ids.lp(value)
    for value in (
        initiator_identity_dh_public,
        responder_identity_dh_public,
        initiator_ephemeral_public,
        responder_signed_pre_key_dh_public,
        responder_one_time_pre_key_dh_public or b"",
    ):
        preimage += ids.lp(value)
    preimage += ids.lp(kem_public_key)
    preimage += ids.lp(kem_ciphertext)
    preimage += ids.lp(signed_pre_key_id)
    preimage += ids.lp(one_time_pre_key_id or "")
    return primitives.sha256(preimage)


def derive_handshake(
    *,
    sender_user_uuid: str,
    sender_device_uuid: str,
    recipient_user_uuid: str,
    recipient_device_uuid: str,
    initiator_identity_dh_seed: bytes,
    initiator_ephemeral_seed: bytes,
    responder_identity_dh_seed: bytes,
    responder_signed_pre_key_dh_seed: bytes,
    responder_signed_pre_key_kem_seed: bytes,
    responder_one_time_pre_key_dh_seed: bytes | None,
    responder_one_time_pre_key_kem_seed: bytes | None,
    signed_pre_key_id: str,
    one_time_pre_key_id: str | None,
    kem_encapsulation_random: bytes,
) -> dict[str, Any]:
    """Derive PQXDH values for both sides and return the public/derived transcript."""

    use_opk = one_time_pre_key_id is not None
    if use_opk != (responder_one_time_pre_key_dh_seed is not None):
        raise ValueError("one_time_pre_key_id and OPK seeds must be set together")
    if use_opk != (responder_one_time_pre_key_kem_seed is not None):
        raise ValueError("one_time_pre_key_id and OPK KEM seed must be set together")

    initiator_identity_public = primitives.x25519_public_key(
        initiator_identity_dh_seed
    )
    initiator_ephemeral_public = primitives.x25519_public_key(
        initiator_ephemeral_seed
    )
    responder_identity_public = primitives.x25519_public_key(
        responder_identity_dh_seed
    )
    responder_spk_dh_public = primitives.x25519_public_key(
        responder_signed_pre_key_dh_seed
    )
    responder_spk_kem_public, responder_spk_kem_private = primitives.ml_kem_768_keypair(
        responder_signed_pre_key_kem_seed
    )

    responder_opk_dh_public: bytes | None = None
    responder_opk_kem_public: bytes | None = None
    responder_opk_kem_private: bytes | None = None
    if use_opk:
        responder_opk_dh_public = primitives.x25519_public_key(
            responder_one_time_pre_key_dh_seed
        )
        responder_opk_kem_public, responder_opk_kem_private = (
            primitives.ml_kem_768_keypair(responder_one_time_pre_key_kem_seed)
        )

    kem_public_key = responder_opk_kem_public or responder_spk_kem_public
    ss_mlkem, kem_ciphertext = primitives.ml_kem_768_encaps(
        kem_public_key, kem_encapsulation_random
    )

    dh1 = primitives.x25519_shared_secret(
        initiator_identity_dh_seed, responder_spk_dh_public
    )
    dh2 = primitives.x25519_shared_secret(
        initiator_ephemeral_seed, responder_identity_public
    )
    dh3 = primitives.x25519_shared_secret(
        initiator_ephemeral_seed, responder_spk_dh_public
    )
    dh4: bytes | None = None
    ss_x25519 = dh1 + dh2 + dh3
    if use_opk:
        dh4 = primitives.x25519_shared_secret(
            initiator_ephemeral_seed, responder_opk_dh_public
        )
        ss_x25519 += dh4

    transcript = build_transcript(
        sender_user_uuid=sender_user_uuid,
        sender_device_uuid=sender_device_uuid,
        recipient_user_uuid=recipient_user_uuid,
        recipient_device_uuid=recipient_device_uuid,
        initiator_identity_dh_public=initiator_identity_public,
        responder_identity_dh_public=responder_identity_public,
        initiator_ephemeral_public=initiator_ephemeral_public,
        responder_signed_pre_key_dh_public=responder_spk_dh_public,
        responder_one_time_pre_key_dh_public=responder_opk_dh_public,
        kem_public_key=kem_public_key,
        kem_ciphertext=kem_ciphertext,
        signed_pre_key_id=signed_pre_key_id,
        one_time_pre_key_id=one_time_pre_key_id,
    )
    session_id = ids.session_id(transcript)
    root_key = primitives.hkdf_sha256(
        ikm=ss_x25519 + ss_mlkem,
        salt=b"\x00" * 32,
        info=b"flora.fscp.v2.root" + transcript,
        length=32,
    )

    responder_dh1 = primitives.x25519_shared_secret(
        responder_signed_pre_key_dh_seed, initiator_identity_public
    )
    responder_dh2 = primitives.x25519_shared_secret(
        responder_identity_dh_seed, initiator_ephemeral_public
    )
    responder_dh3 = primitives.x25519_shared_secret(
        responder_signed_pre_key_dh_seed, initiator_ephemeral_public
    )
    responder_dh4: bytes | None = None
    responder_ss_x25519 = responder_dh1 + responder_dh2 + responder_dh3
    if use_opk:
        responder_dh4 = primitives.x25519_shared_secret(
            responder_one_time_pre_key_dh_seed, initiator_ephemeral_public
        )
        responder_ss_x25519 += responder_dh4

    if use_opk:
        responder_ss_mlkem = primitives.ml_kem_768_decaps(
            responder_opk_kem_private, kem_ciphertext
        )
    else:
        responder_ss_mlkem = primitives.ml_kem_768_decaps(
            responder_spk_kem_private, kem_ciphertext
        )

    responder_root_key = primitives.hkdf_sha256(
        ikm=responder_ss_x25519 + responder_ss_mlkem,
        salt=b"\x00" * 32,
        info=b"flora.fscp.v2.root" + transcript,
        length=32,
    )

    if (
        ss_x25519 != responder_ss_x25519
        or ss_mlkem != responder_ss_mlkem
        or dh1 != responder_dh1
        or dh2 != responder_dh2
        or dh3 != responder_dh3
        or (use_opk and dh4 != responder_dh4)
        or root_key != responder_root_key
    ):
        raise AssertionError("PQXDH initiator/responder derivation mismatch")

    return {
        "public": {
            "initiatorIdentityDhPublicKey": initiator_identity_public,
            "initiatorEphemeralPublicKey": initiator_ephemeral_public,
            "responderIdentityDhPublicKey": responder_identity_public,
            "responderSignedPreKeyDhPublicKey": responder_spk_dh_public,
            "responderSignedPreKeyMlKemPublicKey": responder_spk_kem_public,
            "responderOneTimePreKeyDhPublicKey": responder_opk_dh_public,
            "responderOneTimePreKeyMlKemPublicKey": responder_opk_kem_public,
            "kemPublicKey": kem_public_key,
            "kemCiphertext": kem_ciphertext,
            "kemEncapsulationRandom": kem_encapsulation_random,
            "oneTimePreKeyUsed": use_opk,
        },
        "initiator": {
            "dh1": dh1,
            "dh2": dh2,
            "dh3": dh3,
            "dh4": dh4,
            "ssX25519": ss_x25519,
            "ssMlKem": ss_mlkem,
            "transcript": transcript,
            "sessionId": session_id,
            "rootKey": root_key,
        },
        "responder": {
            "dh1": responder_dh1,
            "dh2": responder_dh2,
            "dh3": responder_dh3,
            "dh4": responder_dh4,
            "ssX25519": responder_ss_x25519,
            "ssMlKem": responder_ss_mlkem,
            "sessionId": session_id,
            "rootKey": responder_root_key,
        },
    }
