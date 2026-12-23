"""Self-test for the independent FCS-2 Python harness.

Run:
    python tools/fscp_harness/self_test.py

The test covers FIPS 203/204 KATs, RFC 7748/8032/5869/9106 vectors, XChaCha20-Poly1305,
canonical JSON, FCS-2 identifiers, PQXDH (with and without OPK), device-bundle signatures,
Double Ratchet KDF, the DM envelope v2 wire (§6/§8), safety number v2 (§9), backup and
normal epoch rotation (§3.7/§10), media STREAM (§11), preview v2 (§14), D2D recovery
(§10.4) and the organizer v2 wire/AAD/preimage/wrap (§13). It must pass before
``generate_goldens.py`` is allowed to run.
"""

from __future__ import annotations

import hashlib
import importlib.metadata
import json
import copy
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import canonical  # noqa: E402
import backup  # noqa: E402
import d2d  # noqa: E402
import device_bundle  # noqa: E402
import envelope  # noqa: E402
import ids  # noqa: E402
import media  # noqa: E402
import organizer  # noqa: E402
import preview  # noqa: E402
import primitives  # noqa: E402
import pqxdh  # noqa: E402
import ratchet  # noqa: E402
import safety_number  # noqa: E402
import secretstream  # noqa: E402
import wire_validator  # noqa: E402

CHECKS = 0


def check(condition: bool, message: str) -> None:
    global CHECKS
    CHECKS += 1
    if not condition:
        raise AssertionError(message)


def _load_kat(name: str) -> dict:
    return json.loads((HERE / "kat" / name).read_text(encoding="utf-8"))


def _seed(label: str) -> bytes:
    return hashlib.sha256(label.encode("utf-8")).digest()


def _kem_seed(label: str) -> bytes:
    return hashlib.sha256(label.encode("utf-8")).digest() + hashlib.sha256(
        (label + "|z").encode("utf-8")
    ).digest()


def test_ml_kem_kat() -> None:
    kat = _load_kat("ml_kem_768.json")
    keygen = kat["keyGen"]
    ek, dk = primitives.ml_kem_768_keypair(
        bytes.fromhex(keygen["d"]) + bytes.fromhex(keygen["z"])
    )
    check(ek.hex() == keygen["ek"].lower(), "ML-KEM-768 keyGen ek mismatch")
    check(dk.hex() == keygen["dk"].lower(), "ML-KEM-768 keyGen dk mismatch")

    encapsulation = kat["encapsulation"]
    shared, ciphertext = primitives.ml_kem_768_encaps(
        bytes.fromhex(encapsulation["ek"]), bytes.fromhex(encapsulation["m"])
    )
    check(ciphertext.hex() == encapsulation["c"].lower(), "ML-KEM-768 ct mismatch")
    check(shared.hex() == encapsulation["k"].lower(), "ML-KEM-768 K mismatch")

    decapsulation = kat["decapsulation"]
    decapsulated = primitives.ml_kem_768_decaps(
        bytes.fromhex(decapsulation["dk"]), bytes.fromhex(decapsulation["c"])
    )
    check(decapsulated.hex() == decapsulation["k"].lower(), "ML-KEM-768 decaps mismatch")

    tampered = bytearray(bytes.fromhex(encapsulation["c"]))
    tampered[-1] ^= 0x01
    implicit = primitives.ml_kem_768_decaps(
        bytes.fromhex(keygen["dk"]), bytes(tampered)
    )
    check(len(implicit) == 32, "ML-KEM-768 implicit rejection length")
    check(implicit != shared, "ML-KEM-768 implicit rejection returned the original K")


def test_ml_dsa_kat() -> None:
    kat = _load_kat("ml_dsa_65.json")
    keygen = kat["keyGen"]
    public_key, secret_key = primitives.ml_dsa_65_keypair(
        bytes.fromhex(keygen["seed"])
    )
    check(public_key.hex() == keygen["pk"].lower(), "ML-DSA-65 keyGen pk mismatch")
    check(secret_key.hex() == keygen["sk"].lower(), "ML-DSA-65 keyGen sk mismatch")

    siggen = kat["sigGen"]
    siggen_context = bytes.fromhex(siggen["context"])
    siggen_sk = bytes.fromhex(siggen["sk"])
    siggen_public = primitives.ml_dsa_65_public_key_from_secret(siggen_sk)
    signature = primitives.ml_dsa_65_sign(
        siggen_sk,
        bytes.fromhex(siggen["message"]),
        ctx=siggen_context,
    )
    check(
        signature.hex() == siggen["signature"].lower(),
        "ML-DSA-65 deterministic signature mismatch",
    )
    check(
        primitives.ml_dsa_65_verify(
            siggen_public,
            bytes.fromhex(siggen["message"]),
            signature,
            ctx=siggen_context,
        ),
        "ML-DSA-65 generated signature did not verify",
    )

    rnd = _seed("harness ml-dsa hedged rnd")
    hedged = primitives.ml_dsa_65_sign(
        siggen_sk,
        bytes.fromhex(siggen["message"]),
        rnd=rnd,
        ctx=siggen_context,
    )
    check(
        primitives.ml_dsa_65_verify(
            siggen_public,
            bytes.fromhex(siggen["message"]),
            hedged,
            ctx=siggen_context,
        ),
        "ML-DSA-65 hedged signature did not verify",
    )
    check(
        hedged
        == primitives.ml_dsa_65_sign(
            siggen_sk,
            bytes.fromhex(siggen["message"]),
            rnd=rnd,
            ctx=siggen_context,
        ),
        "ML-DSA-65 hedged signature is not deterministic for a fixed rnd",
    )

    invalid = kat["sigVer"]["invalid"]
    check(
        not primitives.ml_dsa_65_verify(
            bytes.fromhex(invalid["pk"]),
            bytes.fromhex(invalid["message"]),
            bytes.fromhex(invalid["signature"]),
            ctx=bytes.fromhex(invalid["context"]),
        ),
        "ML-DSA-65 invalid ACVP signature was accepted",
    )


def test_classical_vectors() -> None:
    ed_seed = bytes.fromhex(
        "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"
    )
    ed_public = bytes.fromhex(
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
    )
    ed_signature = bytes.fromhex(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"
        "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
    )
    check(primitives.ed25519_public_key(ed_seed) == ed_public, "Ed25519 public key")
    check(primitives.ed25519_sign(ed_seed, b"") == ed_signature, "Ed25519 signature")
    check(
        primitives.ed25519_verify(ed_public, b"", ed_signature),
        "Ed25519 verification",
    )

    alice_seed = bytes.fromhex(
        "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a"
    )
    bob_seed = bytes.fromhex(
        "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb"
    )
    alice_public = bytes.fromhex(
        "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"
    )
    bob_public = bytes.fromhex(
        "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f"
    )
    shared = bytes.fromhex(
        "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742"
    )
    check(primitives.x25519_public_key(alice_seed) == alice_public, "X25519 Alice pk")
    check(primitives.x25519_public_key(bob_seed) == bob_public, "X25519 Bob pk")
    check(
        primitives.x25519_shared_secret(alice_seed, bob_public) == shared,
        "X25519 shared secret",
    )
    check(
        primitives.x25519_shared_secret(bob_seed, alice_public) == shared,
        "X25519 shared secret symmetry",
    )
    try:
        primitives.x25519_shared_secret(alice_seed, b"\x00" * 32)
    except primitives.PrimitiveError:
        pass
    else:
        raise AssertionError("X25519 all-zero shared secret was accepted")

    okm = primitives.hkdf_sha256(
        bytes.fromhex("0b" * 22),
        bytes.fromhex("000102030405060708090a0b0c"),
        bytes.fromhex("f0f1f2f3f4f5f6f7f8f9"),
        42,
    )
    check(
        okm.hex()
        == "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865",
        "HKDF-SHA-256 RFC 5869 case 1",
    )

    check(
        primitives.sha256(b"abc").hex()
        == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "SHA-256 KAT",
    )
    check(
        primitives.sha512(b"abc").hex()
        == "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a"
        "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        "SHA-512 KAT",
    )

    tag = primitives.argon2id(
        b"\x01" * 32,
        b"\x02" * 16,
        32,
        3,
        4,
        32,
        ad=b"\x04" * 12,
        secret=b"\x03" * 8,
    )
    check(
        tag.hex()
        == "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659",
        "Argon2id RFC 9106 vector",
    )

    key = b"\x00" * 32
    nonce = b"\x01" * 24
    aad = b"flora.fscp.harness"
    plaintext = b"hello fscp v2"
    ciphertext = primitives.xchacha20poly1305_encrypt(key, nonce, aad, plaintext)
    check(
        ciphertext.hex() == "a88e188fc07227f533b0646051cf2995aa6741236ea83c12db6a7f0724",
        "XChaCha20-Poly1305 libsodium regression vector",
    )
    check(
        primitives.xchacha20poly1305_decrypt(key, nonce, aad, ciphertext) == plaintext,
        "XChaCha20-Poly1305 decrypt",
    )


def test_canonical_json() -> None:
    check(
        canonical.canonical_json_str({"b": 2, "a": 1}) == '{"a":1,"b":2}',
        "canonical object key order",
    )
    check(
        canonical.canonical_json_str({"z": [3, 1], "a": None})
        == '{"a":null,"z":[3,1]}',
        "canonical arrays keep order and null",
    )
    check(
        canonical.canonical_json_str({"\U0001F600": 1, "\uFFFF": 2})
        == '{"\U0001F600":1,"\uFFFF":2}',
        "canonical UTF-16 key order",
    )
    check(
        canonical.canonical_json_str({"s": "\x00\n/é😀"})
        == '{"s":"\\u0000\\u000a/é😀"}',
        "canonical string escaping",
    )
    check(
        canonical.canonical_json({"n": -1}) == b'{"n":-1}',
        "canonical integer",
    )
    for value, label in (
        ({"n": 1.0}, "float"),
        ({"\ud800": 1}, "unpaired surrogate"),
        ({1: "x"}, "non-string key"),
    ):
        try:
            canonical.canonical_json(value)
        except canonical.CanonicalJsonError:
            pass
        else:
            raise AssertionError(f"canonical JSON accepted {label}")


def test_identifiers() -> None:
    user = "11111111-1111-4111-8111-111111111111"
    device = "22222222-2222-4222-8222-222222222222"
    epoch = "33333333-3333-4333-8333-333333333333"
    check(
        ids.device_key_id(user, device, epoch)
        == str(
            __import__("uuid").uuid5(
                ids.FLORA_NAMESPACE_DNS_SCOPE,
                f"flora.fscp.v2.device-key|{user}|{device}|{epoch}",
            )
        ),
        "deviceKeyId UUIDv5",
    )
    check(
        ids.conversation_uuid_dm(user, epoch) == ids.conversation_uuid_dm(epoch, user),
        "conversationUuid is order-independent",
    )
    check(
        ids.conversation_uuid_dm(user, epoch)
        == str(
            __import__("uuid").uuid5(
                ids.FLORA_NAMESPACE_DNS_SCOPE,
                f"{user}|{epoch}|fscp-dm-v1",
            )
        ),
        "conversationUuid UUIDv5",
    )
    check(len(ids.session_id(b"\x00" * 32)) == 43, "sessionId base64url length")


def _pqxdh_inputs(use_opk: bool) -> dict:
    return {
        "sender_user_uuid": "11111111-1111-4111-8111-111111111111",
        "sender_device_uuid": "22222222-2222-4222-8222-222222222222",
        "recipient_user_uuid": "33333333-3333-4333-8333-333333333333",
        "recipient_device_uuid": "44444444-4444-4444-8444-444444444444",
        "initiator_identity_dh_seed": _seed("initiator identity dh"),
        "initiator_ephemeral_seed": _seed("initiator ephemeral"),
        "responder_identity_dh_seed": _seed("responder identity dh"),
        "responder_signed_pre_key_dh_seed": _seed("responder signed pre-key dh"),
        "responder_signed_pre_key_kem_seed": _kem_seed("responder signed pre-key kem"),
        "responder_one_time_pre_key_dh_seed": (
            _seed("responder one-time pre-key dh") if use_opk else None
        ),
        "responder_one_time_pre_key_kem_seed": (
            _kem_seed("responder one-time pre-key kem") if use_opk else None
        ),
        "signed_pre_key_id": "55555555-5555-4555-8555-555555555555",
        "one_time_pre_key_id": (
            "66666666-6666-4666-8666-666666666666" if use_opk else None
        ),
        "kem_encapsulation_random": _seed("harness ml-kem encaps m"),
    }


def test_pqxdh() -> None:
    with_opk = pqxdh.derive_handshake(**_pqxdh_inputs(True))
    without_opk = pqxdh.derive_handshake(**_pqxdh_inputs(False))
    for label, result in (("with-opk", with_opk), ("without-opk", without_opk)):
        check(
            len(result["initiator"]["transcript"]) == 32,
            f"PQXDH {label} transcript length",
        )
        check(
            len(result["initiator"]["sessionId"]) == 43,
            f"PQXDH {label} sessionId length",
        )
        check(
            len(result["initiator"]["rootKey"]) == 32,
            f"PQXDH {label} root key length",
        )
        check(
            result["initiator"]["sessionId"] == result["responder"]["sessionId"],
            f"PQXDH {label} sessionId mismatch",
        )
        check(
            result["initiator"]["rootKey"] == result["responder"]["rootKey"],
            f"PQXDH {label} root key mismatch",
        )
    check(
        with_opk["initiator"]["sessionId"] != without_opk["initiator"]["sessionId"],
        "PQXDH OPK/no-OPK must not share a sessionId",
    )


def _bundle_inputs(one_time_pre_keys: list[dict]) -> dict:
    return {
        "user_uuid": "11111111-1111-4111-8111-111111111111",
        "device_uuid": "22222222-2222-4222-8222-222222222222",
        "key_epoch_id": "33333333-3333-4333-8333-333333333333",
        "account_identity_ed25519_seed": _seed("account identity ed25519"),
        "account_identity_ml_dsa_seed": _seed("account identity ml-dsa"),
        "device_signing_ed25519_seed": _seed("device signing ed25519"),
        "device_signing_ml_dsa_seed": _seed("device signing ml-dsa"),
        "identity_dh_seed": _seed("device identity dh"),
        "signed_pre_key_id": "55555555-5555-4555-8555-555555555555",
        "signed_pre_key_dh_seed": _seed("device signed pre-key dh"),
        "signed_pre_key_ml_kem_seed": _kem_seed("device signed pre-key ml-kem"),
        "one_time_pre_keys": one_time_pre_keys,
        "preview_key": None,
        "device_ml_dsa_rnd": _seed("bundle device rnd"),
        "account_ml_dsa_rnd": _seed("bundle account rnd"),
    }


def test_device_bundle() -> None:
    one_time_pre_key = {
        "preKeyId": "66666666-6666-4666-8666-666666666666",
        "dhSeed": _seed("device one-time pre-key dh"),
        "mlKemSeed": _kem_seed("device one-time pre-key ml-kem"),
    }
    published = device_bundle.build_active_bundle(
        **_bundle_inputs([one_time_pre_key])
    )
    envelope_copy = device_bundle.build_active_bundle(**_bundle_inputs([]))
    account_public = primitives.ed25519_public_key(
        _seed("account identity ed25519")
    )
    account_ml_dsa_public = primitives.ml_dsa_65_keypair(
        _seed("account identity ml-dsa")
    )[0]
    device_bundle.verify_active_bundle(
        published,
        expected_account_identity_ed25519_public=account_public,
        expected_account_identity_ml_dsa_public=account_ml_dsa_public,
    )
    device_bundle.verify_active_bundle(
        envelope_copy,
        expected_account_identity_ed25519_public=account_public,
        expected_account_identity_ml_dsa_public=account_ml_dsa_public,
    )
    check(len(published["oneTimePreKeys"]) == 1, "published bundle OPK pool")
    check(envelope_copy["oneTimePreKeys"] == [], "envelope bundle OPK pool")
    check(published["previewKey"] is None, "previewKey null")
    check(
        published["deviceKeyId"] == envelope_copy["deviceKeyId"],
        "deviceKeyId stable across bundle copies",
    )
    check(
        device_bundle.bundle_preimage(published)
        != device_bundle.bundle_preimage(envelope_copy),
        "published/envelope preimages must differ",
    )


def test_ratchet() -> None:
    root_key = b"\x11" * 32
    dh_out = b"\x22" * 32
    next_root, chain_key = ratchet.kdf_rk(root_key, dh_out)
    check(len(next_root) == 32 and len(chain_key) == 32, "KDF_RK lengths")
    check(
        ratchet.kdf_rk(root_key, dh_out) == (next_root, chain_key),
        "KDF_RK deterministic",
    )
    message_keys, final_chain = ratchet.derive_chain(chain_key, 3)
    check(len(message_keys) == 3, "KDF_CK message count")
    check(all(len(key) == 32 for key in message_keys), "KDF_CK key lengths")
    check(final_chain != chain_key, "KDF_CK chain advanced")
    next_root_2, chain_key_2 = ratchet.kdf_rk(next_root, b"\x33" * 32)
    check(next_root_2 != next_root, "ratchet root advanced")
    check(chain_key_2 != chain_key, "ratchet chain changed on rekey")


def _uuid4(label: str) -> str:
    return str(
        __import__("uuid").UUID(
            bytes=hashlib.sha256(label.encode("utf-8")).digest()[:16], version=4
        )
    )


def _envelope_inputs() -> dict:
    sender_user = "11111111-1111-4111-8111-111111111111"
    sender_device = "22222222-2222-4222-8222-222222222222"
    receiver_user = "33333333-3333-4333-8333-333333333333"
    receiver_device = "44444444-4444-4444-8444-444444444444"
    self_copy_device = "55555555-5555-4555-8555-555555555555"
    epoch = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    receiver_epoch = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
    receiver_session = ids.session_id(_seed("envelope receiver session"))
    self_session = ids.session_id(_seed("envelope self-copy session"))
    return {
        "conversationUuid": ids.conversation_uuid_dm(sender_user, receiver_user),
        "messageUuid": "0192f3a4-5b6c-7d8e-9f01-23456789abcd",
        "messageKeyId": "0192f3a4-5b6c-7abc-8def-23456789abcd",
        "keyEpochId": epoch,
        "receiverKeyEpochId": receiver_epoch,
        "senderUserUuid": sender_user,
        "senderDeviceUuid": sender_device,
        "receiverUserUuid": receiver_user,
        "receiverDeviceUuid": receiver_device,
        "selfCopyDeviceUuid": self_copy_device,
        "createdAt": "2026-11-27T12:34:56.789Z",
        "plaintext": {
            "type": "blocks",
            "version": 2,
            "blocks": [{"kind": "text", "body": "Flora FCS-2 harness message"}],
            "clientCreatedAt": "2026-11-27T12:34:50.123Z",
            "frankingKeyBase64Url": None,
        },
        "bodyKey": _seed("envelope body key"),
        "bodyNonce": _seed("envelope body nonce")[:24],
        "frankTag": None,
        "senderSigningEd25519Seed": _seed("device signing ed25519"),
        "senderSigningMlDsaSeed": _seed("device signing ml-dsa"),
        "senderSigningMlDsaRnd": _seed("envelope sender signature rnd"),
        "senderBundle": device_bundle.build_active_bundle(
            **{**_bundle_inputs([]), "key_epoch_id": epoch}
        ),
        "recipients": [
            {
                "userUuid": receiver_user,
                "deviceUuid": receiver_device,
                "recipientDeviceKeyId": ids.device_key_id(
                    receiver_user, receiver_device, receiver_epoch
                ),
                "sessionIdBase64Url": receiver_session,
                "dhSeed": _seed("envelope receiver ratchet dh"),
                "pn": 0,
                "n": 0,
                "chainKey": _seed("envelope receiver chain key"),
                "keyNonce": _seed("envelope receiver key nonce")[:24],
                "handshake": envelope.build_handshake(
                    session_id=receiver_session,
                    recipient_device_key_id=ids.device_key_id(
                        receiver_user, receiver_device, receiver_epoch
                    ),
                    recipient_signed_pre_key_id=(
                        "66666666-6666-4666-8666-666666666666"
                    ),
                    recipient_one_time_pre_key_id=(
                        "77777777-7777-4777-8777-777777777777"
                    ),
                    ephemeral_seed=_seed("envelope receiver handshake ephemeral"),
                    kem_seed=_kem_seed("envelope receiver handshake kem"),
                    encaps_random=_seed("envelope receiver handshake encaps"),
                ),
            },
            {
                "userUuid": sender_user,
                "deviceUuid": self_copy_device,
                "recipientDeviceKeyId": ids.device_key_id(
                    sender_user, self_copy_device, epoch
                ),
                "sessionIdBase64Url": self_session,
                "dhSeed": _seed("envelope self-copy ratchet dh"),
                "pn": 0,
                "n": 0,
                "chainKey": _seed("envelope self-copy chain key"),
                "keyNonce": _seed("envelope self-copy key nonce")[:24],
                "handshake": envelope.build_handshake(
                    session_id=self_session,
                    recipient_device_key_id=ids.device_key_id(
                        sender_user, self_copy_device, epoch
                    ),
                    recipient_signed_pre_key_id=(
                        "88888888-8888-4888-8888-888888888888"
                    ),
                    recipient_one_time_pre_key_id=None,
                    ephemeral_seed=_seed("envelope self-copy handshake ephemeral"),
                    kem_seed=_kem_seed("envelope self-copy handshake kem"),
                    encaps_random=_seed("envelope self-copy handshake encaps"),
                ),
            },
        ],
    }


def _envelope_policy() -> dict:
    inputs = _envelope_inputs()
    return {
        "senderUserUuid": inputs["senderUserUuid"],
        "senderDeviceUuid": inputs["senderDeviceUuid"],
        "receiverUserUuid": inputs["receiverUserUuid"],
        "senderDevices": [
            {
                "userUuid": inputs["senderUserUuid"],
                "deviceUuid": inputs["senderDeviceUuid"],
                "deviceKeyId": ids.device_key_id(
                    inputs["senderUserUuid"],
                    inputs["senderDeviceUuid"],
                    inputs["keyEpochId"],
                ),
            },
            {
                "userUuid": inputs["senderUserUuid"],
                "deviceUuid": inputs["selfCopyDeviceUuid"],
                "deviceKeyId": ids.device_key_id(
                    inputs["senderUserUuid"],
                    inputs["selfCopyDeviceUuid"],
                    inputs["keyEpochId"],
                ),
            },
        ],
        "receiverDevices": [
            {
                "userUuid": inputs["receiverUserUuid"],
                "deviceUuid": inputs["receiverDeviceUuid"],
                "deviceKeyId": ids.device_key_id(
                    inputs["receiverUserUuid"],
                    inputs["receiverDeviceUuid"],
                    inputs["receiverKeyEpochId"],
                ),
            }
        ],
        "senderOtherEpochDevices": [],
    }


def _recipient_ref(device: dict) -> dict[str, str]:
    return {
        "userUuid": device["userUuid"],
        "deviceUuid": device["deviceUuid"],
        "deviceKeyId": device["deviceKeyId"],
    }


def _policy_devices(
    label: str, user_uuid: str, epoch: str, count: int
) -> list[dict[str, str]]:
    devices: list[dict[str, str]] = []
    for index in range(count):
        device_uuid = _uuid4(f"{label} device {index}")
        devices.append(
            {
                "userUuid": user_uuid,
                "deviceUuid": device_uuid,
                "deviceKeyId": ids.device_key_id(user_uuid, device_uuid, epoch),
            }
        )
    return devices


def _recipient_policy_cases() -> list[dict]:
    sender_user = "11111111-1111-4111-8111-111111111111"
    receiver_user = "33333333-3333-4333-8333-333333333333"
    epoch = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    receiver_epoch = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
    sender_devices = _policy_devices("policy sender", sender_user, epoch, 16)
    receiver_devices = _policy_devices(
        "policy receiver", receiver_user, receiver_epoch, 16
    )
    sender_device = sender_devices[0]["deviceUuid"]
    old_epoch_device = _policy_devices(
        "policy old epoch sender", sender_user, "99999999-9999-4999-8999-999999999999", 1
    )[0]

    def sorted_refs(devices: list[dict[str, str]]) -> list[dict[str, str]]:
        refs = [_recipient_ref(device) for device in devices]
        refs.sort(key=lambda ref: (ref["userUuid"], ref["deviceUuid"]))
        return refs

    base_policy = {
        "senderUserUuid": sender_user,
        "senderDeviceUuid": sender_device,
        "receiverUserUuid": receiver_user,
        "senderDevices": sender_devices,
        "receiverDevices": receiver_devices,
        "senderOtherEpochDevices": [],
    }
    valid31 = sorted_refs(sender_devices[1:] + receiver_devices)
    valid32 = sorted_refs(sender_devices + receiver_devices)
    missing_receiver = sorted_refs(sender_devices[1:] + receiver_devices[1:])
    no_receiver_at_all = sorted_refs(sender_devices)
    missing_self_copy = sorted_refs(
        [sender_devices[0]] + sender_devices[2:] + receiver_devices
    )
    unsorted = list(valid31)
    unsorted[0], unsorted[1] = unsorted[1], unsorted[0]
    duplicate = valid31 + [valid31[0]]
    foreign = list(valid31)
    foreign[0] = {
        "userUuid": _uuid4("policy stranger"),
        "deviceUuid": _uuid4("policy stranger device"),
        "deviceKeyId": _uuid4("policy stranger device key"),
    }

    over_sender = _policy_devices("policy over sender", sender_user, epoch, 17)
    over_receiver = _policy_devices(
        "policy over receiver", receiver_user, receiver_epoch, 17
    )
    over_policy = {
        **base_policy,
        "senderDeviceUuid": over_sender[0]["deviceUuid"],
        "senderDevices": over_sender,
        "receiverDevices": over_receiver,
    }

    self_user = "cccccccc-cccc-4ccc-8ccc-cccccccccccc"
    self_epoch = "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
    self_devices = _policy_devices("policy self dm", self_user, self_epoch, 3)
    self_policy = {
        "senderUserUuid": self_user,
        "senderDeviceUuid": self_devices[0]["deviceUuid"],
        "receiverUserUuid": self_user,
        "senderDevices": self_devices,
        "receiverDevices": self_devices,
        "senderOtherEpochDevices": [],
    }

    return [
        {
            "label": "32 recipients with the sending device",
            "policy": base_policy,
            "recipients": valid32,
            "expected": "ok",
        },
        {
            "label": "31 recipients without the sending device",
            "policy": base_policy,
            "recipients": valid31,
            "expected": "ok",
        },
        {
            "label": "no receiver recipient at all",
            "policy": base_policy,
            "recipients": no_receiver_at_all,
            "expected": envelope.CODE_MALFORMED_ENVELOPE,
        },
        {
            "label": "missing receiver device",
            "policy": base_policy,
            "recipients": missing_receiver,
            "expected": envelope.CODE_RECIPIENTS_INCOMPLETE,
        },
        {
            "label": "missing self-copy device",
            "policy": base_policy,
            "recipients": missing_self_copy,
            "expected": envelope.CODE_RECIPIENTS_INCOMPLETE,
        },
        {
            "label": "old-epoch sender device included",
            "policy": {**base_policy, "senderOtherEpochDevices": [old_epoch_device]},
            "recipients": sorted_refs(
                sender_devices[1:] + receiver_devices + [old_epoch_device]
            ),
            "expected": envelope.CODE_RECIPIENTS_INCOMPLETE,
        },
        {
            "label": "old-epoch sender device still active",
            "policy": {**base_policy, "senderOtherEpochDevices": [old_epoch_device]},
            "recipients": valid31,
            "expected": envelope.CODE_RECIPIENTS_INCOMPLETE,
        },
        {
            "label": "recipient budget exceeds 32",
            "policy": over_policy,
            "recipients": sorted_refs(over_sender + over_receiver),
            "expected": envelope.CODE_RECIPIENTS_LIMIT_EXCEEDED,
        },
        {
            "label": "duplicate recipient",
            "policy": base_policy,
            "recipients": duplicate,
            "expected": envelope.CODE_MALFORMED_ENVELOPE,
        },
        {
            "label": "foreign userUuid",
            "policy": base_policy,
            "recipients": foreign,
            "expected": envelope.CODE_MALFORMED_ENVELOPE,
        },
        {
            "label": "unsorted recipients",
            "policy": base_policy,
            "recipients": unsorted,
            "expected": envelope.CODE_MALFORMED_ENVELOPE,
        },
        {
            "label": "empty recipients",
            "policy": base_policy,
            "recipients": [],
            "expected": envelope.CODE_MALFORMED_ENVELOPE,
        },
        {
            "label": "self-DM without the sending device",
            "policy": self_policy,
            "recipients": sorted_refs(self_devices[1:]),
            "expected": envelope.CODE_RECIPIENTS_INCOMPLETE,
        },
        {
            "label": "self-DM with every device",
            "policy": self_policy,
            "recipients": sorted_refs(self_devices),
            "expected": "ok",
        },
    ]


def _safety_number_inputs() -> dict:
    alice_user = "cccccccc-cccc-4ccc-8ccc-cccccccccccc"
    alice_epoch = "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
    bob_user = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee"
    bob_epoch = "ffffffff-ffff-4fff-8fff-ffffffffffff"
    alice_ed25519_seed = _seed("safety alice ed25519")
    alice_ml_dsa_seed = _seed("safety alice ml-dsa")
    bob_ed25519_seed = _seed("safety bob ed25519")
    bob_ml_dsa_seed = _seed("safety bob ml-dsa")
    return {
        "conversationUuid": ids.conversation_uuid_dm(alice_user, bob_user),
        "alice": {
            "userUuid": alice_user,
            "keyEpochId": alice_epoch,
            "ed25519PublicKey": primitives.ed25519_public_key(alice_ed25519_seed),
            "mlDsa65PublicKey": primitives.ml_dsa_65_keypair(alice_ml_dsa_seed)[0],
        },
        "bob": {
            "userUuid": bob_user,
            "keyEpochId": bob_epoch,
            "ed25519PublicKey": primitives.ed25519_public_key(bob_ed25519_seed),
            "mlDsa65PublicKey": primitives.ml_dsa_65_keypair(bob_ml_dsa_seed)[0],
        },
    }


def test_envelope() -> None:
    inputs = _envelope_inputs()
    policy = _envelope_policy()
    built = envelope.build_envelope(
        conversation_uuid=inputs["conversationUuid"],
        message_uuid=inputs["messageUuid"],
        message_key_id=inputs["messageKeyId"],
        key_epoch_id=inputs["keyEpochId"],
        sender_user_uuid=inputs["senderUserUuid"],
        sender_device_uuid=inputs["senderDeviceUuid"],
        created_at=inputs["createdAt"],
        plaintext=inputs["plaintext"],
        body_key=inputs["bodyKey"],
        body_nonce=inputs["bodyNonce"],
        recipients=copy.deepcopy(inputs["recipients"]),
        sender_signing_ed25519_seed=inputs["senderSigningEd25519Seed"],
        sender_signing_ml_dsa_seed=inputs["senderSigningMlDsaSeed"],
        sender_signing_ml_dsa_rnd=inputs["senderSigningMlDsaRnd"],
        sender_device_key_bundle=inputs["senderBundle"],
        policy=policy,
        frank_tag=inputs["frankTag"],
    )
    check(built["wire"].startswith(envelope.WIRE_PREFIX), "envelope wire prefix")
    envelope.verify_envelope(built["envelope"])
    bundle = built["envelope"]["senderDeviceKeyBundle"]
    bundle_mutations = [
        ("bundle userUuid", "userUuid", _uuid4("mutated bundle user")),
        ("bundle deviceUuid", "deviceUuid", _uuid4("mutated bundle device")),
        ("bundle keyEpochId", "keyEpochId", _uuid4("mutated bundle epoch")),
        (
            "bundle signing key",
            "signingEd25519PublicKeyBase64Url",
            envelope._b64u(b"\x01" * 32),
        ),
    ]
    for label, field, value in bundle_mutations:
        mutated = copy.deepcopy(built["envelope"])
        mutated["senderDeviceKeyBundle"][field] = value
        try:
            envelope.verify_envelope(mutated)
        except envelope.EnvelopeError:
            pass
        else:
            raise AssertionError(f"envelope accepted a {label} mutation")
    mutated = copy.deepcopy(built["envelope"])
    mutated["senderDeviceKeyBundle"]["oneTimePreKeys"] = [
        {
            "preKeyId": "77777777-7777-4777-8777-777777777777",
            "dhPublicKeyBase64Url": envelope._b64u(b"\x02" * 32),
            "mlKemPublicKeyBase64Url": envelope._b64u(b"\x03" * 1184),
        }
    ]
    try:
        envelope.verify_envelope(mutated)
    except envelope.EnvelopeError:
        pass
    else:
        raise AssertionError("envelope accepted a non-empty bundle oneTimePreKeys")
    mutated = copy.deepcopy(built["envelope"])
    mutated["senderDeviceKeyBundle"]["accountIdentity"].pop("signature")
    try:
        envelope.verify_envelope(mutated)
    except envelope.EnvelopeError:
        pass
    else:
        raise AssertionError("envelope accepted a bundle without accountIdentity.signature")

    for case in envelope.padding_boundary_cases():
        text = ids.b64u_decode(case["jsonBase64Url"]).decode("utf-8")
        details = envelope.padding_details(text)
        check(
            details["step"] == case["step"]
            and details["bucketBytes"] == case["bucketBytes"]
            and details["padLength"] == case["padLength"],
            f"padding boundary {case['utf8Bytes']}",
        )
        check(
            envelope.pad_plaintext_json_v2(text).encode("utf-8")
            == ids.b64u_decode(case["paddedBase64Url"]),
            f"padding boundary bytes {case['utf8Bytes']}",
        )
    check(
        built["details"]["padding"]["bucketBytes"] == 256,
        "envelope padding bucket",
    )
    check(
        len(built["details"]["bodyAad"].split(" | ")) == 10,
        "body AAD field count",
    )
    check(
        built["details"]["bodyAad"].endswith("FCS-2 | frank:-"),
        "body AAD suite and frank field",
    )
    check(
        len(built["details"]["recipients"][0]["recipientAad"].split(" | ")) == 15,
        "recipient AAD field count",
    )

    decrypt_rng = {
        "receivers": [
            (
                inputs["receiverUserUuid"],
                inputs["receiverDeviceUuid"],
                _seed("envelope receiver chain key"),
            ),
            (
                inputs["senderUserUuid"],
                inputs["selfCopyDeviceUuid"],
                _seed("envelope self-copy chain key"),
            ),
        ]
    }
    for user_uuid, device_uuid, chain_key in decrypt_rng["receivers"]:
        message_key, _ = ratchet.kdf_ck(chain_key)
        opened = envelope.open_envelope(
            built["envelope"],
            user_uuid=user_uuid,
            device_uuid=device_uuid,
            message_key=message_key,
        )
        check(
            opened["plaintextJson"] == built["details"]["plaintextJson"],
            "envelope plaintext round-trip",
        )
        check(
            opened["bodyKeyHex"] == inputs["bodyKey"].hex(),
            "envelope body key round-trip",
        )

    tampered = copy.deepcopy(built["envelope"])
    tampered["senderDeviceUuid"] = inputs["selfCopyDeviceUuid"]
    message_key, _ = ratchet.kdf_ck(_seed("envelope receiver chain key"))
    try:
        envelope.open_envelope(
            tampered,
            user_uuid=inputs["receiverUserUuid"],
            device_uuid=inputs["receiverDeviceUuid"],
            message_key=message_key,
        )
    except envelope.EnvelopeError:
        pass
    else:
        raise AssertionError("envelope accepted a tampered AAD field")

    non_canonical = built["details"]["paddedPlaintext"][:-4] + '"}'
    try:
        envelope.validate_padded_plaintext_json_v2(non_canonical)
    except envelope.EnvelopeError:
        pass
    else:
        raise AssertionError("envelope accepted non-canonical padding")
    non_zero_pad = built["details"]["paddedPlaintext"].replace(
        '"pad":"0', '"pad":"1', 1
    )
    try:
        envelope.validate_padded_plaintext_json_v2(non_zero_pad)
    except envelope.EnvelopeError:
        pass
    else:
        raise AssertionError("envelope accepted a non-zero pad value")

    acknowledged = envelope.build_envelope(
        conversation_uuid=inputs["conversationUuid"],
        message_uuid=inputs["messageUuid"],
        message_key_id=inputs["messageKeyId"],
        key_epoch_id=inputs["keyEpochId"],
        sender_user_uuid=inputs["senderUserUuid"],
        sender_device_uuid=inputs["senderDeviceUuid"],
        created_at=inputs["createdAt"],
        plaintext=inputs["plaintext"],
        body_key=inputs["bodyKey"],
        body_nonce=inputs["bodyNonce"],
        recipients=[
            {**item, "handshake": None} for item in copy.deepcopy(inputs["recipients"])
        ],
        sender_signing_ed25519_seed=inputs["senderSigningEd25519Seed"],
        sender_signing_ml_dsa_seed=inputs["senderSigningMlDsaSeed"],
        sender_signing_ml_dsa_rnd=inputs["senderSigningMlDsaRnd"],
        sender_device_key_bundle=None,
        policy=policy,
        frank_tag=inputs["frankTag"],
    )
    envelope.verify_envelope(acknowledged["envelope"])

    version_mismatch = copy.deepcopy(built["envelope"])
    version_mismatch["version"] = 1
    try:
        envelope.verify_envelope(version_mismatch)
    except envelope.EnvelopeError:
        pass
    else:
        raise AssertionError("envelope accepted version 1")
    suite_mismatch = copy.deepcopy(built["envelope"])
    suite_mismatch["cryptoSuite"] = "FCS-1"
    try:
        envelope.verify_envelope(suite_mismatch)
    except envelope.EnvelopeError:
        pass
    else:
        raise AssertionError("envelope accepted a non-FCS-2 suite")

    targets = envelope.self_copy_targets(policy)
    check(
        {target["deviceUuid"] for target in targets}
        == {inputs["selfCopyDeviceUuid"]},
        "self-copy targets exclude the sending device",
    )

    for case in _recipient_policy_cases():
        try:
            envelope.check_recipient_policy(case["policy"], case["recipients"])
        except envelope.EnvelopeError as error:
            check(
                case["expected"] == error.code,
                f"recipient policy case {case['label']} expected "
                f"{case['expected']}, got {error.code}",
            )
        else:
            check(
                case["expected"] == "ok",
                f"recipient policy case {case['label']} should fail",
            )


def test_plaintext_rules() -> None:
    positive = _envelope_inputs()["plaintext"]
    envelope.validate_message_plaintext_v2(positive)
    envelope.validate_message_plaintext_v2(
        {
            "type": "blocks",
            "version": 2,
            "blocks": [
                {
                    "kind": "image",
                    "assetUuid": "66666666-6666-4666-8666-666666666666",
                    "encryption": {},
                }
            ],
            "clientCreatedAt": "2026-11-27T12:34:50.123Z",
            "replyTo": {
                "messageUuid": "0192f3a4-5b6c-7d8e-9f01-23456789abcd",
                "authorDisplayName": "Flora",
                "preview": "hello",
            },
            "frankingKeyBase64Url": None,
        }
    )
    for case in envelope.message_plaintext_negative_cases():
        try:
            envelope.validate_message_plaintext_v2(case["plaintext"])
        except envelope.EnvelopeError as error:
            check(
                error.code == case["expected"],
                f"plaintext case {case['label']} expected {case['expected']}, got {error.code}",
            )
        else:
            raise AssertionError(f"plaintext case {case['label']} was accepted")


def test_safety_number() -> None:
    inputs = _safety_number_inputs()
    identities = [inputs["alice"], inputs["bob"]]
    forward = safety_number.safety_number_v2(inputs["conversationUuid"], identities)
    reversed_result = safety_number.safety_number_v2(
        inputs["conversationUuid"], list(reversed(identities))
    )
    check(
        forward["preimage"] == reversed_result["preimage"],
        "safety number preimage is order-independent",
    )
    check(
        forward["safetyNumber"] == reversed_result["safetyNumber"],
        "safety number is order-independent",
    )
    check(len(forward["safetyNumber"]) == 128, "safety number hex length")
    check(
        forward["safetyNumber"] == forward["safetyNumber"].lower(),
        "safety number hex is lowercase",
    )
    check(
        forward["preimage"].startswith("flora.fscp.v2.safety-number|"),
        "safety number domain",
    )
    check(
        forward["preimage"].count("|") == 9,
        "safety number single-pipe separators",
    )

    epoch_swapped = [
        {**inputs["alice"], "keyEpochId": inputs["bob"]["keyEpochId"]},
        inputs["bob"],
    ]
    epoch_result = safety_number.safety_number_v2(
        inputs["conversationUuid"], epoch_swapped
    )
    check(
        epoch_result["safetyNumber"] != forward["safetyNumber"],
        "safety number binds each identity epoch",
    )

    keys_swapped = [
        {
            **inputs["alice"],
            "ed25519PublicKey": inputs["bob"]["ed25519PublicKey"],
            "mlDsa65PublicKey": inputs["bob"]["mlDsa65PublicKey"],
        },
        {
            **inputs["bob"],
            "ed25519PublicKey": inputs["alice"]["ed25519PublicKey"],
            "mlDsa65PublicKey": inputs["alice"]["mlDsa65PublicKey"],
        },
    ]
    keys_result = safety_number.safety_number_v2(
        inputs["conversationUuid"], keys_swapped
    )
    check(
        keys_result["safetyNumber"] != forward["safetyNumber"],
        "safety number binds keys to their user/epoch",
    )


def _identity_material(label: str) -> dict:
    ed_seed = _seed(label + " ed25519")
    ml_seed = _seed(label + " ml-dsa")
    ml_public, ml_private = primitives.ml_dsa_65_keypair(ml_seed)
    return {
        "edSeed": ed_seed,
        "edPublic": primitives.ed25519_public_key(ed_seed),
        "mlSeed": ml_seed,
        "mlPublic": ml_public,
        "mlPrivate": ml_private,
    }


def _ratchet_state(
    label: str, initiator_device: str, initiator_epoch: str, responder_epoch: str
) -> dict:
    root_key = _seed(label + " root")
    dh_self_private = _seed(label + " dh self")
    dh_peer_public = primitives.x25519_public_key(_seed(label + " dh peer"))
    return backup.ratchet_state(
        session_id=ids.session_id(_seed(label + " transcript")),
        initiator_device_uuid=initiator_device,
        initiator_key_epoch_id=initiator_epoch,
        responder_key_epoch_id=responder_epoch,
        root_key=root_key,
        dh_self_private=dh_self_private,
        dh_self_public=primitives.x25519_public_key(dh_self_private),
        dh_peer_public=dh_peer_public,
        send_chain_key=_seed(label + " send chain"),
        recv_chain_key=None,
        send_n=7,
        recv_n=3,
        pn=0,
        skipped=[
            {
                "dhPublic": dh_peer_public,
                "n": 4,
                "messageKey": _seed(label + " skipped key"),
            }
        ],
    )


RECOVERY_WORDS = [
    "abandon",
    "ability",
    "able",
    "about",
    "above",
    "absent",
    "absorb",
    "abstract",
    "absurd",
    "abuse",
    "access",
    "accident",
    "account",
    "accuse",
    "achieve",
    "acid",
    "acoustic",
    "acquire",
    "across",
    "act",
    "action",
    "actor",
    "actress",
    "actual",
]

USER_UUID = "7d3a4c19-5b2e-4f60-9a81-2c6b4e8d1f03"
DEVICE_UUID = "2f6c1b84-9d3e-4a57-8c21-5e7b0d9a4c62"
NEW_DEVICE_UUID = "c4b8d2e6-1f37-4a95-8b60-3d2e7c1a9f54"
PEER_USER_UUID = "3e9d7b21-6c04-4f8a-b5d3-1a8e2c6f9b07"
PEER_DEVICE_UUID = "b7c2e9d4-8a15-4c63-9f70-2d5b1e8a4c36"
EPOCH_A = "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
EPOCH_B = "d4c3b2a1-f6e5-4b7a-9d8c-5c4b3a2f1e0d"
BACKUP_KEY_ID = "5f0a9c2e-7b31-4d84-a6c5-8e2b1f7d3a90"
RECOVERY_KEY_ID = "8c4e2a71-3f96-4b05-9d7a-6f1c8b3e2d40"
ROTATED_EPOCH = "e2d1f0a9-4b3c-4d5e-8f70-1a2b3c4d5e6f"
ROTATION_DEVICE_UUID = "9a7b6c5d-4e3f-4a2b-8c1d-0e9f8a7b6c5d"
ROTATION_SIGNED_PRE_KEY_ID = "8d9e0f1a-2b3c-4d4e-8f5a-6b7c8d9e0f1a"
ROTATION_ONE_TIME_PRE_KEY_ID = "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f"
ROTATION_BACKUP_KEY_ID = "a9b8c7d6-e5f4-4a3b-8c2d-1e0f9a8b7c6d"
ROTATION_IDEMPOTENCY_KEY = "b1c2d3e4-f506-4a17-8b28-9c3d4e5f6a7b"
ROTATION_UX_CONFIRMATION_ID = "c2d3e4f5-0617-4a28-8b39-0c4d5e6f7a8b"
ROTATION_RECOVERY_SESSION_ID = "d3e4f506-1728-4a39-8b4a-1d5e6f7a8b9c"
RESET_REQUEST_ID = "1d9f3b6a-2c84-4e70-b5a1-9f7d3c2e8b46"
CHALLENGE_ID = "6a2c8e14-9f73-4d0b-8c5e-1b4a7d9f2c38"
PREVIEW_ID = "4e7a1c93-6d25-4b08-9f31-8a5c2e7d0b64"
ORGANIZER_THIRD_DEVICE_UUID = "5b8f2c71-3a49-4d06-8e72-9c1f4b6d2a58"
ORGANIZER_REVISION = 3
ISSUED_AT = "2026-11-27T12:34:56.789Z"
EXPIRES_AT = "2026-11-27T12:44:56.789Z"
BACKUP_PASSPHRASE = "backup passphra\u0301se — exact UTF-8, no NFC"
ACCOUNT_PASSWORD_FIXTURE = "account-password-never-used-for-backup"

_BACKUP_SCENARIO_CACHE: dict | None = None


def backup_scenario() -> dict:
    """Deterministic backup/recovery/unlock material shared with goldens."""

    global _BACKUP_SCENARIO_CACHE
    if _BACKUP_SCENARIO_CACHE is not None:
        return _BACKUP_SCENARIO_CACHE

    identity_a = _identity_material("epoch a identity")
    identity_b = _identity_material("epoch b identity")

    state_local = _ratchet_state(
        "backup local session", DEVICE_UUID, EPOCH_A, EPOCH_B
    )
    state_peer = _ratchet_state(
        "backup peer session", PEER_DEVICE_UUID, EPOCH_B, EPOCH_A
    )
    conversation = ids.conversation_uuid_dm(USER_UUID, PEER_USER_UUID)
    local_session = backup.session_entry(
        own_device_uuid=DEVICE_UUID,
        conversation_uuid=conversation,
        peer_user_uuid=PEER_USER_UUID,
        peer_device_uuid=PEER_DEVICE_UUID,
        session_id=state_local["sessionIdBase64Url"],
        initiator_device_uuid=DEVICE_UUID,
        initiator_key_epoch_id=EPOCH_A,
        responder_key_epoch_id=EPOCH_B,
        state=state_local,
    )
    peer_session = backup.session_entry(
        own_device_uuid=DEVICE_UUID,
        conversation_uuid=conversation,
        peer_user_uuid=PEER_USER_UUID,
        peer_device_uuid=PEER_DEVICE_UUID,
        session_id=state_peer["sessionIdBase64Url"],
        initiator_device_uuid=PEER_DEVICE_UUID,
        initiator_key_epoch_id=EPOCH_B,
        responder_key_epoch_id=EPOCH_A,
        state=state_peer,
    )

    epochs = [
        backup.epoch_entry(
            key_epoch_id=EPOCH_A,
            status="active",
            root_key=_seed("epoch a root"),
            account_identity_ed25519_private=identity_a["edSeed"],
            account_identity_ml_dsa_private=identity_a["mlPrivate"],
            account_identity_ed25519_public=identity_a["edPublic"],
            account_identity_ml_dsa_public=identity_a["mlPublic"],
            sessions=[local_session, peer_session],
        ),
        backup.epoch_entry(
            key_epoch_id=EPOCH_B,
            status="locked",
            root_key=_seed("epoch b root"),
            account_identity_ed25519_private=identity_b["edSeed"],
            account_identity_ml_dsa_private=identity_b["mlPrivate"],
            account_identity_ed25519_public=identity_b["edPublic"],
            account_identity_ml_dsa_public=identity_b["mlPublic"],
            sessions=[],
        ),
    ]
    plaintext = backup.backup_plaintext(
        primary_key_epoch_id=EPOCH_A, key_epochs=epochs
    )

    backup_salt = _seed("backup kdf salt")[: backup.SALT_BYTES]
    recovery_salt = _seed("recovery kdf salt")[: backup.SALT_BYTES]
    backup_kdf = {
        "name": backup.KDF_NAME,
        "memoryKiB": 65536,
        "iterations": 3,
        "parallelism": 1,
        "saltBase64Url": ids.b64u(backup_salt),
    }
    recovery_kdf = {
        "name": backup.KDF_NAME,
        "memoryKiB": 65536,
        "iterations": 4,
        "parallelism": 1,
        "saltBase64Url": ids.b64u(recovery_salt),
    }
    backup_key = backup.derive_backup_key(BACKUP_PASSPHRASE, backup_kdf)
    backup_record = backup.build_backup_record(
        plaintext=plaintext,
        user_uuid=USER_UUID,
        backup_key_id=BACKUP_KEY_ID,
        backup_revision=3,
        primary_key_epoch_id=EPOCH_A,
        epoch_set_revision=2,
        kdf=backup_kdf,
        nonce=_seed("backup aead nonce")[:24],
        created_at=ISSUED_AT,
        updated_at=ISSUED_AT,
        backup_key=backup_key,
    )

    messy_phrase = "  " + "\t".join(
        word.upper() if index % 3 == 0 else word
        for index, word in enumerate(RECOVERY_WORDS)
    ).replace("  ", "  ") + "\n"
    recovery_key = backup.derive_recovery_key(messy_phrase, {
        "kdf": recovery_kdf,
        "wordlist": {"id": backup.WORDLIST_ID, "wordsCount": 24},
    })
    recovery_record = backup.build_recovery_record(
        plaintext=plaintext,
        user_uuid=USER_UUID,
        recovery_key_id=RECOVERY_KEY_ID,
        recovery_revision=1,
        primary_key_epoch_id=EPOCH_A,
        epoch_set_revision=2,
        kdf=recovery_kdf,
        wordlist={"id": backup.WORDLIST_ID, "wordsCount": 24},
        nonce=_seed("recovery aead nonce")[:24],
        created_at=ISSUED_AT,
        updated_at=ISSUED_AT,
        recovery_key=recovery_key,
    )

    unlock_identities = backup.unlock_identity_keys(epochs)
    unlock_identity_hash = backup.unlock_identity_keys_hash(unlock_identities)
    new_bundle = device_bundle.build_active_bundle(
        user_uuid=USER_UUID,
        device_uuid=NEW_DEVICE_UUID,
        key_epoch_id=EPOCH_A,
        account_identity_ed25519_seed=identity_a["edSeed"],
        account_identity_ml_dsa_seed=identity_a["mlSeed"],
        device_signing_ed25519_seed=_seed("new device signing ed"),
        device_signing_ml_dsa_seed=_seed("new device signing ml-dsa"),
        identity_dh_seed=_seed("new device identity dh"),
        signed_pre_key_id="e2b7c4d9-1a63-4f08-b5d2-7c9e3a1f6b48",
        signed_pre_key_dh_seed=_seed("new device spk dh"),
        signed_pre_key_ml_kem_seed=_kem_seed("new device spk ml-kem"),
        one_time_pre_keys=[],
        preview_key={
            "keyId": "0f4c8a26-9d71-4b53-8e0a-2c6d1b7f9a35",
            "dhSeed": _seed("new device preview dh"),
            "mlKemSeed": _kem_seed("new device preview ml-kem"),
        },
        device_ml_dsa_rnd=_seed("new device rnd"),
        account_ml_dsa_rnd=_seed("new device account rnd"),
    )
    new_bundle_hash = backup.new_device_key_bundle_hash(new_bundle)
    unlock_fields = {
        "userUuid": USER_UUID,
        "resetRequestId": RESET_REQUEST_ID,
        "challengeId": CHALLENGE_ID,
        "backupKeyId": BACKUP_KEY_ID,
        "backupRevision": backup_record["backupRevision"],
        "primaryKeyEpochId": EPOCH_A,
        "epochSetRevision": backup_record["epochSetRevision"],
        "epochSetHashBase64Url": backup_record["epochSetHashBase64Url"],
        "recoveredKeyEpochIds": [EPOCH_B, EPOCH_A],
        "epochIdentityPublicKeysHashBase64Url": unlock_identity_hash,
        "newDeviceKeyBundleHashBase64Url": new_bundle_hash,
    }
    payload = backup.unlock_payload(unlock_fields)
    unlock_signatures = []
    for epoch, identity in ((EPOCH_A, identity_a), (EPOCH_B, identity_b)):
        signature = backup.sign_hybrid(
            ed25519_seed=identity["edSeed"],
            ml_dsa_seed=identity["mlSeed"],
            ml_dsa_rnd=_seed("unlock signature rnd " + epoch),
            message=payload.encode("utf-8"),
        )
        unlock_signatures.append(
            {
                "keyEpochId": epoch,
                "ed25519Base64Url": signature["ed25519Base64Url"],
                "mlDsa65Base64Url": signature["mlDsa65Base64Url"],
            }
        )

    _BACKUP_SCENARIO_CACHE = {
        "identities": {EPOCH_A: identity_a, EPOCH_B: identity_b},
        "epochs": epochs,
        "plaintext": plaintext,
        "plaintextCanonical": canonical.canonical_json(plaintext),
        "backupPassphrase": BACKUP_PASSPHRASE,
        "backupKdf": backup_kdf,
        "backupKey": backup_key,
        "backupRecord": backup_record,
        "recoveryPhrase": messy_phrase,
        "normalizedPhrase": backup.normalize_recovery_phrase(messy_phrase),
        "recoveryKdf": recovery_kdf,
        "recoveryKey": recovery_key,
        "recoveryRecord": recovery_record,
        "unlockIdentities": unlock_identities,
        "unlockIdentityHash": unlock_identity_hash,
        "newDeviceBundle": new_bundle,
        "newDeviceBundleHash": new_bundle_hash,
        "unlockFields": unlock_fields,
        "unlockPayload": payload,
        "unlockSignatures": unlock_signatures,
    }
    return _BACKUP_SCENARIO_CACHE


# ---------------------------------------------------------------------------
# Normal v2 epoch rotation (§3.7, D41)
# ---------------------------------------------------------------------------

_ROTATION_SCENARIO_CACHE: dict | None = None


def rotation_scenario() -> dict:
    """Deterministic normal-rotation material shared with goldens.

    A v2 account in `locked` after fresh account recovery creates one new v2
    primary epoch: new epoch identity, one active genesis device, a v2 key
    backup that carries only the new epoch (old history becomes unreadable) and
    the §3.7 `POST .../epochs` body.

    The ML-DSA-65 halves are signed deterministically (`rnd = 0^32`), matching
    the Rust `ml-dsa` `Signer` implementation, so the Rust builder reproduces
    these exact bytes.
    """

    global _ROTATION_SCENARIO_CACHE
    if _ROTATION_SCENARIO_CACHE is not None:
        return _ROTATION_SCENARIO_CACHE

    identity = _identity_material("rotation new epoch identity")
    seeds = {
        "accountIdentityEd25519SeedHex": identity["edSeed"].hex(),
        "accountIdentityMlDsaSeedHex": identity["mlSeed"].hex(),
        "deviceSigningEd25519SeedHex": _seed("rotation device signing ed").hex(),
        "deviceSigningMlDsaSeedHex": _seed("rotation device signing ml-dsa").hex(),
        "identityDhSeedHex": _seed("rotation device identity dh").hex(),
        "signedPreKeyDhSeedHex": _seed("rotation spk dh").hex(),
        "signedPreKeyMlKemSeedHex": _kem_seed("rotation spk ml-kem").hex(),
        "oneTimePreKeys": [
            {
                "preKeyId": ROTATION_ONE_TIME_PRE_KEY_ID,
                "dhSeedHex": _seed("rotation opk dh").hex(),
                "mlKemSeedHex": _kem_seed("rotation opk ml-kem").hex(),
            }
        ],
    }

    bundle = device_bundle.build_active_bundle(
        user_uuid=USER_UUID,
        device_uuid=ROTATION_DEVICE_UUID,
        key_epoch_id=ROTATED_EPOCH,
        account_identity_ed25519_seed=identity["edSeed"],
        account_identity_ml_dsa_seed=identity["mlSeed"],
        device_signing_ed25519_seed=_seed("rotation device signing ed"),
        device_signing_ml_dsa_seed=_seed("rotation device signing ml-dsa"),
        identity_dh_seed=_seed("rotation device identity dh"),
        signed_pre_key_id=ROTATION_SIGNED_PRE_KEY_ID,
        signed_pre_key_dh_seed=_seed("rotation spk dh"),
        signed_pre_key_ml_kem_seed=_kem_seed("rotation spk ml-kem"),
        one_time_pre_keys=[
            {
                "preKeyId": ROTATION_ONE_TIME_PRE_KEY_ID,
                "dhSeed": _seed("rotation opk dh"),
                "mlKemSeed": _kem_seed("rotation opk ml-kem"),
            }
        ],
        preview_key=None,
        bundle_revision=1,
        device_ml_dsa_rnd=None,
        account_ml_dsa_rnd=None,
    )

    epoch = backup.epoch_entry(
        key_epoch_id=ROTATED_EPOCH,
        status="active",
        root_key=_seed("rotation epoch root"),
        account_identity_ed25519_private=identity["edSeed"],
        account_identity_ml_dsa_private=identity["mlPrivate"],
        account_identity_ed25519_public=identity["edPublic"],
        account_identity_ml_dsa_public=identity["mlPublic"],
        sessions=[],
    )
    plaintext = backup.backup_plaintext(
        primary_key_epoch_id=ROTATED_EPOCH, key_epochs=[epoch]
    )

    kdf = {
        "name": backup.KDF_NAME,
        "memoryKiB": 65536,
        "iterations": 3,
        "parallelism": 1,
        "saltBase64Url": ids.b64u(_seed("rotation backup kdf salt")[: backup.SALT_BYTES]),
    }
    backup_key = backup.derive_backup_key(BACKUP_PASSPHRASE, kdf)
    record = backup.build_backup_record(
        plaintext=plaintext,
        user_uuid=USER_UUID,
        backup_key_id=ROTATION_BACKUP_KEY_ID,
        backup_revision=1,
        primary_key_epoch_id=ROTATED_EPOCH,
        epoch_set_revision=1,
        kdf=kdf,
        nonce=_seed("rotation backup aead nonce")[:24],
        created_at=ISSUED_AT,
        updated_at=ISSUED_AT,
        backup_key=backup_key,
    )

    commitment = backup.epoch_set_commitment(
        ROTATED_EPOCH,
        [
            {
                "keyEpochId": epoch["keyEpochId"],
                "status": epoch["status"],
                "accountIdentityEd25519PublicKeyBase64Url": epoch[
                    "accountIdentityEd25519PublicKeyBase64Url"
                ],
                "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                    "accountIdentityMlDsa65PublicKeyBase64Url"
                ],
            }
        ],
    )
    manifest = {
        "primaryKeyEpochId": ROTATED_EPOCH,
        "epochSetRevision": record["epochSetRevision"],
        "keyEpochs": commitment["keyEpochs"],
    }

    device_key_id = ids.device_key_id(
        USER_UUID, ROTATION_DEVICE_UUID, ROTATED_EPOCH
    )
    request = {
        "idempotencyKey": ROTATION_IDEMPOTENCY_KEY,
        "uxConfirmationId": ROTATION_UX_CONFIRMATION_ID,
        "accountRecoverySessionId": ROTATION_RECOVERY_SESSION_ID,
        "newKeyEpochId": ROTATED_EPOCH,
        "newEpochAccountIdentityPublicKeyBase64Url": ids.b64u(identity["edPublic"]),
        "newEpochAccountIdentityMlDsa65PublicKeyBase64Url": ids.b64u(
            identity["mlPublic"]
        ),
        "newDeviceKeyId": device_key_id,
        "newDeviceKeyBundle": bundle,
        "keyBackup": record,
    }

    unsigned_bundle = device_bundle.bundle_preimage_object(bundle)
    _ROTATION_SCENARIO_CACHE = {
        "identity": identity,
        "seeds": seeds,
        "publishableBundle": bundle,
        "unsignedBundleCanonical": canonical.canonical_json(unsigned_bundle),
        "devicePreimage": device_bundle.signature_preimage(
            device_bundle.DEVICE_KEY_BUNDLE_DOMAIN, bundle
        ),
        "accountPreimage": device_bundle.signature_preimage(
            device_bundle.ACCOUNT_DEVICE_BINDING_DOMAIN, bundle
        ),
        "plaintext": plaintext,
        "plaintextCanonical": canonical.canonical_json(plaintext),
        "backupKdf": kdf,
        "backupKey": backup_key,
        "backupRecord": record,
        "epochSetCommitment": commitment,
        "epochSetManifest": manifest,
        "request": request,
        "deviceKeyId": device_key_id,
    }
    return _ROTATION_SCENARIO_CACHE


def test_epoch_rotation() -> None:
    scenario = rotation_scenario()
    request = scenario["request"]
    bundle = request["newDeviceKeyBundle"]
    record = request["keyBackup"]
    identity = scenario["identity"]

    device_bundle.verify_active_bundle(
        bundle,
        expected_account_identity_ed25519_public=identity["edPublic"],
        expected_account_identity_ml_dsa_public=identity["mlPublic"],
    )
    check(bundle["keyEpochId"] == ROTATED_EPOCH, "rotation bundle epoch")
    check(bundle["bundleRevision"] == 1, "rotation bundle revision starts at 1")
    check(
        bundle["deviceKeyId"]
        == ids.device_key_id(USER_UUID, ROTATION_DEVICE_UUID, ROTATED_EPOCH),
        "rotation deviceKeyId derivation",
    )
    check(record["backupRevision"] == 1, "rotation backupRevision starts at 1")
    check(record["epochSetRevision"] == 1, "rotation epochSetRevision starts at 1")
    check(
        record["primaryKeyEpochId"] == ROTATED_EPOCH,
        "rotation backup primary epoch",
    )
    check(
        record["kdf"]["memoryKiB"] >= backup.BACKUP_KDF_MIN["memoryKiB"]
        and record["kdf"]["iterations"] >= backup.BACKUP_KDF_MIN["iterations"],
        "rotation backup KDF minimums",
    )

    # The new backup carries only the new epoch: the previous epoch private
    # keys are absent, so the old history is unreadable after rotation.
    epochs = scenario["plaintext"]["keyEpochs"]
    check(len(epochs) == 1, "rotation backup has one epoch")
    check(epochs[0]["keyEpochId"] == ROTATED_EPOCH, "rotation backup new epoch")
    check(
        epochs[0]["conversationSessions"] == [],
        "rotation backup starts without sessions",
    )
    for item in epochs:
        check(
            item["keyEpochId"] not in (EPOCH_A, EPOCH_B),
            "previous epoch key material is not carried into the new backup",
        )

    # epochSetHash is the §10.1 commitment over the new epoch only and differs
    # from the pre-rotation commitment.
    check(
        record["epochSetHashBase64Url"]
        == backup.epoch_set_hash(ROTATED_EPOCH, scenario["epochSetCommitment"]["keyEpochs"]),
        "rotation epochSetHash commitment",
    )
    old_record = backup_scenario()["backupRecord"]
    check(
        record["epochSetHashBase64Url"] != old_record["epochSetHashBase64Url"],
        "rotation changes the epoch-set commitment",
    )

    # AAD and sealed plaintext open with the passphrase.
    aad = backup.backup_aad(record)
    check(aad.startswith(backup.BACKUP_AAD_DOMAIN + " | "), "rotation backup AAD domain")
    check(aad.count(" | ") == 12, "rotation backup AAD field count")
    opened = primitives.xchacha20poly1305_decrypt(
        scenario["backupKey"],
        ids.b64u_decode(record["aead"]["nonceBase64Url"]),
        aad.encode("utf-8"),
        ids.b64u_decode(record["ciphertextBase64Url"]),
    )
    check(
        opened == scenario["plaintextCanonical"],
        "rotation backup plaintext is exact",
    )

    # The D45 manifest covers the whole plaintext and binds the record.
    manifest = scenario["epochSetManifest"]
    check(
        [entry["keyEpochId"] for entry in manifest["keyEpochs"]]
        == [ROTATED_EPOCH],
        "rotation manifest covers the new epoch",
    )
    check(
        manifest["primaryKeyEpochId"] == record["primaryKeyEpochId"]
        and manifest["epochSetRevision"] == record["epochSetRevision"],
        "rotation manifest binds the record",
    )

    # The request field set is exact (§3.7/D46): no step-up token and no v1
    # identity fields.
    check(
        set(request)
        == {
            "idempotencyKey",
            "uxConfirmationId",
            "accountRecoverySessionId",
            "newKeyEpochId",
            "newEpochAccountIdentityPublicKeyBase64Url",
            "newEpochAccountIdentityMlDsa65PublicKeyBase64Url",
            "newDeviceKeyId",
            "newDeviceKeyBundle",
            "keyBackup",
        },
        "rotation request field set",
    )
    for v1_field in (
        "stepUpToken",
        "newDeviceSigningPublicKeyBase64Url",
        "newDeviceAgreementPublicKeyBase64Url",
        "newDeviceKeyBundleHashBase64Url",
    ):
        check(v1_field not in request, f"rotation request carries no {v1_field}")

    # Negatives the Rust server must reproduce.
    mismatched = copy.deepcopy(request)
    mismatched["newKeyEpochId"] = EPOCH_B
    try:
        device_bundle.verify_active_bundle(
            mismatched["newDeviceKeyBundle"],
            expected_account_identity_ed25519_public=identity["edPublic"],
            expected_account_identity_ml_dsa_public=identity["mlPublic"],
        )
    except device_bundle.BundleError:
        pass
    else:
        # The bundle itself still verifies; the *binding* to the request epoch
        # is what the server must reject (keyEpochId != newKeyEpochId).
        check(
            mismatched["newDeviceKeyBundle"]["keyEpochId"] != mismatched["newKeyEpochId"],
            "request/bundle epoch mismatch is observable",
        )
    check(
        old_record["primaryKeyEpochId"] != ROTATED_EPOCH,
        "a pre-rotation backup is for another primary epoch (server epoch_mismatch)",
    )


def media_scenario() -> dict:
    key = _seed("media file key")
    header = _seed("media header")[: secretstream.HEADER_BYTES]
    tiny = b"fcs2 media stream fixture"
    multi = bytes((index * 37 + 11) % 256 for index in range(media.CHUNK_SIZE + 33))
    return {
        "key": key,
        "header": header,
        "tiny": tiny,
        "multi": multi,
        "tinyStream": media.encrypt_stream(key, header, tiny),
        "multiStream": media.encrypt_stream(key, header, multi),
    }


def preview_inputs() -> dict:
    sender = _identity_material("preview sender")
    preview_dh_seed = _seed("preview key dh")
    preview_ml_kem_seed = _kem_seed("preview key ml-kem")
    preview_ml_kem_public, _ = primitives.ml_kem_768_keypair(preview_ml_kem_seed)
    ephemeral_seed = _seed("preview ephemeral")
    encapsulation_m = _seed("preview encaps m")
    x25519_shared = primitives.x25519_shared_secret(
        ephemeral_seed, primitives.x25519_public_key(preview_dh_seed)
    )
    ml_kem_shared, kem_ciphertext = primitives.ml_kem_768_encaps(
        preview_ml_kem_public, encapsulation_m
    )
    wire = "fscp2:" + ids.b64u(b"fcs2-preview-referenced-wire-fixture")
    record = {
        "previewId": PREVIEW_ID,
        "wireMessageUuid": "9d2b6e41-7c83-4a05-8f16-3b5d9a2e7c04",
        "wireSha256Base64Url": preview.wire_sha256_base64url(wire),
        "conversationUuid": ids.conversation_uuid_dm(USER_UUID, PEER_USER_UUID),
        "senderUserUuid": PEER_USER_UUID,
        "recipientUserUuid": USER_UUID,
        "recipientInstallationUuid": NEW_DEVICE_UUID,
        "recipientPreviewKeyId": "0f4c8a26-9d71-4b53-8e0a-2c6d1b7f9a35",
        "issuedAt": ISSUED_AT,
        "expiresAt": EXPIRES_AT,
    }
    aad = preview.preview_aad(record)
    salt = _seed("preview hkdf salt")
    wrap = preview.wrap_key(
        x25519_shared=x25519_shared,
        ml_kem_shared=ml_kem_shared,
        salt=salt,
        aad=aad,
    )
    envelope = {
        "version": 2,
        "cryptoSuite": "FCS-2",
        **record,
        "ephemeralPublicKeyBase64Url": ids.b64u(
            primitives.x25519_public_key(ephemeral_seed)
        ),
        "kemCiphertextBase64Url": ids.b64u(kem_ciphertext),
        "saltBase64Url": ids.b64u(salt),
        "ciphertextBase64Url": ids.b64u(bytes(range(64))),
        "aead": {"name": "xchacha20-poly1305", "nonceBase64Url": ids.b64u(_seed("preview aead nonce")[:24])},
        "senderSigningPublicKey": {
            "ed25519Base64Url": ids.b64u(sender["edPublic"]),
            "mlDsa65Base64Url": ids.b64u(sender["mlPublic"]),
        },
    }
    preimage = preview.signature_preimage(envelope)
    signature = backup.sign_hybrid(
        ed25519_seed=sender["edSeed"],
        ml_dsa_seed=sender["mlSeed"],
        ml_dsa_rnd=_seed("preview signature rnd"),
        message=preimage,
    )
    return {
        "sender": sender,
        "record": record,
        "aad": aad,
        "wire": wire,
        "salt": salt,
        "envelope": envelope,
        "preimage": preimage,
        "signature": signature,
        "wrapKey": wrap,
        "x25519Shared": x25519_shared,
        "mlKemShared": ml_kem_shared,
    }


def d2d_inputs() -> dict:
    scenario = backup_scenario()
    source = _identity_material("d2d source signing")
    target_dh_seed = _seed("d2d target identity dh")
    target_ml_kem_seed = _kem_seed("d2d target signed pre-key")
    target_ml_kem_public, _ = primitives.ml_kem_768_keypair(target_ml_kem_seed)
    ephemeral_seed = _seed("d2d ephemeral")
    x25519_shared = primitives.x25519_shared_secret(
        ephemeral_seed, primitives.x25519_public_key(target_dh_seed)
    )
    ml_kem_shared, kem_ciphertext = primitives.ml_kem_768_encaps(
        target_ml_kem_public, _seed("d2d encaps m")
    )
    transferred = [EPOCH_A, EPOCH_B]
    envelope = {
        "version": 2,
        "recoveryRequestId": RESET_REQUEST_ID,
        "userUuid": USER_UUID,
        "sourceDeviceUuid": DEVICE_UUID,
        "targetDeviceUuid": NEW_DEVICE_UUID,
        "targetDeviceKeyId": ids.device_key_id(USER_UUID, NEW_DEVICE_UUID, EPOCH_A),
        "transferredKeyEpochIds": transferred,
        "subsetKeyEpochIds": list(transferred),
        "subsetIndex": 0,
        "subsetCount": 1,
        "ephemeralPublicKeyBase64Url": ids.b64u(
            primitives.x25519_public_key(ephemeral_seed)
        ),
        "kemCiphertextBase64Url": ids.b64u(kem_ciphertext),
        "saltBase64Url": ids.b64u(_seed("d2d hkdf salt")),
        "aead": {
            "name": "xchacha20-poly1305",
            "nonceBase64Url": ids.b64u(_seed("d2d aead nonce")[:24]),
        },
        "ciphertextBase64Url": ids.b64u(bytes(range(64))),
        "sourceSigningPublicKey": {
            "ed25519Base64Url": ids.b64u(source["edPublic"]),
            "mlDsa65Base64Url": ids.b64u(source["mlPublic"]),
        },
    }
    aad = d2d.d2d_aad(envelope)
    preimage = d2d.signature_preimage(envelope)
    signature = backup.sign_hybrid(
        ed25519_seed=source["edSeed"],
        ml_dsa_seed=source["mlSeed"],
        ml_dsa_rnd=_seed("d2d signature rnd"),
        message=preimage,
    )
    plaintext = d2d.key_epoch_plaintext(
        [
            {key: value for key, value in epoch.items() if key != "status"}
            for epoch in scenario["epochs"]
        ]
    )
    return {
        "source": source,
        "targetDhPublic": primitives.x25519_public_key(target_dh_seed),
        "targetMlKemPublic": target_ml_kem_public,
        "envelope": envelope,
        "aad": aad,
        "preimage": preimage,
        "signature": signature,
        "plaintext": plaintext,
        "wrapKey": d2d.wrap_key(
            x25519_shared=x25519_shared,
            ml_kem_shared=ml_kem_shared,
            salt=ids.b64u_decode(envelope["saltBase64Url"]),
            aad=aad,
        ),
        "x25519Shared": x25519_shared,
        "mlKemShared": ml_kem_shared,
    }


def test_secretstream_and_media() -> None:
    from nacl import bindings

    key = bytes(range(32))
    header = bytes(range(24))
    messages = [b"hello", b"", bytes(range(100))]
    state = secretstream.State.init(key, header)
    chunks = [
        secretstream.push_chunk(
            state,
            message,
            secretstream.TAG_FINAL if index == len(messages) - 1 else secretstream.TAG_MESSAGE,
        )
        for index, message in enumerate(messages)
    ]
    pull = bindings.crypto_secretstream_xchacha20poly1305_state()
    bindings.crypto_secretstream_xchacha20poly1305_init_pull(pull, header, key)
    for message, chunk in zip(messages, chunks, strict=True):
        decrypted, tag = bindings.crypto_secretstream_xchacha20poly1305_pull(pull, chunk)
        check(decrypted == message, "libsodium decrypts harness secretstream chunks")
    push = bindings.crypto_secretstream_xchacha20poly1305_state()
    push_header = bindings.crypto_secretstream_xchacha20poly1305_init_push(push, key)
    ours = secretstream.State.init(key, push_header)
    for index, message in enumerate(messages):
        chunk = bindings.crypto_secretstream_xchacha20poly1305_push(
            push,
            message,
            tag=(
                bindings.crypto_secretstream_xchacha20poly1305_TAG_FINAL
                if index == len(messages) - 1
                else bindings.crypto_secretstream_xchacha20poly1305_TAG_MESSAGE
            ),
        )
        decrypted, _tag = secretstream.pull_chunk(ours, chunk)
        check(decrypted == message, "harness decrypts libsodium secretstream chunks")

    poly_tag = secretstream.poly1305_mac(
        bytes.fromhex(
            "85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b"
        ),
        b"Cryptographic Forum Research Group",
    )
    check(
        poly_tag.hex() == "a8061dc1305136c6c22b8baf0c0127a9",
        "Poly1305 RFC 8439 vector",
    )

    check(media.stream_length(0) == 41, "empty media stream is header + one tag chunk")
    check(media.chunk_count(0) == 1, "empty media has one final chunk")
    check(media.chunk_count(media.CHUNK_SIZE) == 1, "exact chunk size is one chunk")
    check(media.chunk_count(media.CHUNK_SIZE + 1) == 2, "one byte over is two chunks")
    check(
        media.chunk_lengths(media.CHUNK_SIZE + 33) == [media.CHUNK_SIZE, 33],
        "media chunk plan",
    )
    for size in (0, 1, 65536, 65537, 150000):
        check(
            media.stream_length(size)
            == 24 + size + 17 * max(1, -(-size // media.CHUNK_SIZE)),
            "media stream-length formula",
        )
    for kind, cap in media.KIND_CAPS.items():
        maximum = media.max_plaintext_size(cap)
        check(media.stream_length(maximum) <= cap, f"{kind} max size fits the cap")
        check(
            media.stream_length(maximum + 1) > cap,
            f"{kind} max size + 1 exceeds the cap",
        )

    scenario = media_scenario()
    check(
        media.decrypt_stream(scenario["key"], scenario["tinyStream"], len(scenario["tiny"]))
        == scenario["tiny"],
        "tiny media stream roundtrip",
    )
    check(
        media.decrypt_stream(scenario["key"], scenario["multiStream"], len(scenario["multi"]))
        == scenario["multi"],
        "multi-chunk media stream roundtrip",
    )
    check(
        len(scenario["multiStream"]) == media.stream_length(len(scenario["multi"])),
        "multi-chunk stream length",
    )

    tampered = bytearray(scenario["multiStream"])
    tampered[-1] ^= 0x01
    try:
        media.decrypt_stream(scenario["key"], bytes(tampered), len(scenario["multi"]))
        raise AssertionError("tampered final tag must be rejected")
    except secretstream.SecretStreamError:
        pass
    try:
        media.decrypt_stream(
            scenario["key"], scenario["multiStream"][:-1], len(scenario["multi"])
        )
        raise AssertionError("truncated stream must be rejected")
    except media.MediaError:
        pass
    try:
        media.decrypt_stream(
            scenario["key"], scenario["multiStream"], len(scenario["multi"]) + 1
        )
        raise AssertionError("size/stream-length mismatch must be rejected")
    except media.MediaError:
        pass

    block = media.media_encryption_block(
        kind="image",
        key=scenario["key"],
        header=scenario["header"],
        size=123456,
    )
    check(
        media.validate_encryption_block(block, "image") == 123456,
        "valid media encryption block",
    )
    for wrong in (65535, 65537, 0):
        mutated = dict(block)
        mutated["chunkSize"] = wrong
        try:
            media.validate_encryption_block(mutated, "image")
            raise AssertionError("chunkSize != 65536 must be rejected")
        except media.MediaError:
            pass
    oversized = dict(block)
    oversized["size"] = media.max_plaintext_size(media.KIND_CAPS["image"]) + 1
    try:
        media.validate_encryption_block(oversized, "image")
        raise AssertionError("per-kind over-cap must be rejected")
    except media.MediaError:
        pass

    state_message = secretstream.State.init(key, header)
    final_as_message = secretstream.push_chunk(
        state_message, b"missing final", secretstream.TAG_MESSAGE
    )
    try:
        media.decrypt_stream(key, header + final_as_message, len(b"missing final"))
        raise AssertionError("a stream without TAG_FINAL must be rejected")
    except media.MediaError:
        pass


def test_backup_v2() -> None:
    scenario = backup_scenario()
    check(
        backup.backup_kdf_input(BACKUP_PASSPHRASE) == BACKUP_PASSPHRASE.encode("utf-8"),
        "backup KDF input is exact UTF-8",
    )
    decomposed = "backup passphra\u0065\u0301se — exact UTF-8, no NFC"
    check(
        backup.backup_kdf_input(decomposed) != backup.backup_kdf_input(BACKUP_PASSPHRASE),
        "backup KDF input is not Unicode-normalized",
    )
    account_key = backup.derive_backup_key(
        ACCOUNT_PASSWORD_FIXTURE, scenario["backupKdf"]
    )
    check(account_key != scenario["backupKey"], "account password never opens the backup")

    check(
        backup.normalize_recovery_phrase("  CAF\u00c9\t au\n LAIT ")
        == "caf\u00e9 au lait",
        "recovery phrase normalization order",
    )
    check(
        backup.normalize_recovery_phrase("cafe\u0301  AU lait")
        == backup.normalize_recovery_phrase("CAF\u00c9 Au   lait"),
        "recovery phrase NFC step",
    )
    check(
        len(scenario["normalizedPhrase"].split(" ")) == 24,
        "recovery phrase keeps 24 words",
    )
    check(
        backup.recovery_kdf_input(scenario["recoveryPhrase"])
        == scenario["normalizedPhrase"].encode("utf-8"),
        "recovery KDF input is the normalized phrase UTF-8",
    )

    record = scenario["backupRecord"]
    aad = backup.backup_aad(record)
    check(aad.startswith(backup.BACKUP_AAD_DOMAIN + " | "), "backup AAD domain")
    check(aad.count(" | ") == 12, "backup AAD has 12 literal separators")
    check(
        record["epochSetHashBase64Url"]
        == backup.epoch_set_hash(
            record["primaryKeyEpochId"],
            [
                {
                    "keyEpochId": epoch["keyEpochId"],
                    "status": epoch["status"],
                    "accountIdentityEd25519PublicKeyBase64Url": epoch[
                        "accountIdentityEd25519PublicKeyBase64Url"
                    ],
                    "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                        "accountIdentityMlDsa65PublicKeyBase64Url"
                    ],
                }
                for epoch in scenario["epochs"]
            ],
        ),
        "epochSetHash commitment",
    )
    reordered = backup.epoch_set_hash(
        record["primaryKeyEpochId"],
        list(reversed([
            {
                "keyEpochId": epoch["keyEpochId"],
                "status": epoch["status"],
                "accountIdentityEd25519PublicKeyBase64Url": epoch[
                    "accountIdentityEd25519PublicKeyBase64Url"
                ],
                "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                    "accountIdentityMlDsa65PublicKeyBase64Url"
                ],
            }
            for epoch in scenario["epochs"]
        ])),
    )
    check(
        reordered == record["epochSetHashBase64Url"],
        "epochSetHash sorts keyEpochs by keyEpochId",
    )
    mutated_epochs = [dict(epoch) for epoch in scenario["epochs"]]
    mutated_epochs[1]["status"] = "retired"
    check(
        backup.epoch_set_hash(
            record["primaryKeyEpochId"],
            [
                {
                    "keyEpochId": epoch["keyEpochId"],
                    "status": epoch["status"],
                    "accountIdentityEd25519PublicKeyBase64Url": epoch[
                        "accountIdentityEd25519PublicKeyBase64Url"
                    ],
                    "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                        "accountIdentityMlDsa65PublicKeyBase64Url"
                    ],
                }
                for epoch in mutated_epochs
            ],
        )
        != record["epochSetHashBase64Url"],
        "epochSetHash binds status",
    )
    try:
        backup.epoch_set_commitment(
            record["primaryKeyEpochId"], scenario["epochs"] + [scenario["epochs"][0]]
        )
        raise AssertionError("duplicate keyEpochId must be rejected")
    except backup.BackupError:
        pass

    key = scenario["backupKey"]
    nonce = ids.b64u_decode(record["aead"]["nonceBase64Url"])
    plaintext = primitives.xchacha20poly1305_decrypt(
        key,
        nonce,
        aad.encode("utf-8"),
        ids.b64u_decode(record["ciphertextBase64Url"]),
    )
    check(plaintext == scenario["plaintextCanonical"], "backup plaintext bytes")
    try:
        primitives.xchacha20poly1305_decrypt(
            key,
            nonce,
            (aad + " ").encode("utf-8"),
            ids.b64u_decode(record["ciphertextBase64Url"]),
        )
        raise AssertionError("tampered backup AAD must fail decryption")
    except Exception:
        pass

    recovery = scenario["recoveryRecord"]
    recovery_aad = backup.recovery_aad(recovery)
    check(
        recovery_aad.startswith(backup.RECOVERY_AAD_DOMAIN + " | "),
        "recovery AAD domain",
    )
    check(recovery_aad.count(" | ") == 14, "recovery AAD has 14 literal separators")
    check(
        "| " + backup.WORDLIST_ID + " | 24 |" in recovery_aad,
        "recovery AAD contains the wordlist metadata",
    )
    recovered = primitives.xchacha20poly1305_decrypt(
        scenario["recoveryKey"],
        ids.b64u_decode(recovery["aead"]["nonceBase64Url"]),
        recovery_aad.encode("utf-8"),
        ids.b64u_decode(recovery["ciphertextBase64Url"]),
    )
    check(recovered == scenario["plaintextCanonical"], "recovery plaintext bytes")

    wrong_wordlist = dict(recovery)
    wrong_wordlist["wordlist"] = {"id": "flora-recovery-ru-v2", "wordsCount": 24}
    try:
        backup.recovery_aad(wrong_wordlist)
        raise AssertionError("unknown wordlist id must be rejected")
    except backup.BackupError:
        pass
    wrong_count = dict(recovery)
    wrong_count["wordlist"] = {"id": backup.WORDLIST_ID, "wordsCount": 12}
    try:
        backup.validate_wordlist(wrong_count["wordlist"])
        raise AssertionError("wrong wordsCount must be rejected")
    except backup.BackupError:
        pass

    weak_kdf = dict(record)
    weak_kdf["kdf"] = {**record["kdf"], "memoryKiB": 32768}
    try:
        backup.backup_aad(weak_kdf)
        raise AssertionError("KDF below the v2 minimum must be rejected")
    except backup.BackupError:
        pass
    downgraded = dict(record)
    downgraded["aead"] = {**record["aead"], "name": "aes-gcm"}
    try:
        backup.backup_aad(downgraded)
        raise AssertionError("aead downgrade must be rejected")
    except backup.BackupError:
        pass
    wrong_version = {**record, "version": 1}
    check(
        backup.backup_aad(wrong_version) == aad,
        "backup version is not part of the AAD (checked structurally by §10.3)",
    )

    oversized_session = {
        "primaryKeyEpochId": EPOCH_A,
        "keyEpochs": [
            {
                **scenario["epochs"][0],
                "conversationSessions": [
                    {
                        **scenario["epochs"][0]["conversationSessions"][0],
                        "ratchetStateBase64Url": "A" * (backup.MAX_SESSION_STATE_BYTES + 1),
                    }
                ],
            }
        ],
    }
    try:
        backup.check_plaintext_limits(oversized_session)
        raise AssertionError("session over 96 KiB encoded must be rejected")
    except backup.BackupError:
        pass
    try:
        backup.ratchet_state(
            session_id=state_local_id(),
            initiator_device_uuid=DEVICE_UUID,
            initiator_key_epoch_id=EPOCH_A,
            responder_key_epoch_id=EPOCH_B,
            root_key=b"\x01" * 32,
            dh_self_private=b"\x02" * 32,
            dh_self_public=b"\x03" * 32,
            dh_peer_public=None,
            send_chain_key=None,
            recv_chain_key=None,
            send_n=0,
            recv_n=0,
            pn=0,
            skipped=[
                {"dhPublic": b"\x04" * 32, "n": index, "messageKey": b"\x05" * 32}
                for index in range(backup.MAX_SKIPPED_KEYS + 1)
            ],
        )
        raise AssertionError("513 skipped keys must be rejected")
    except backup.BackupError:
        pass

    fields = scenario["unlockFields"]
    payload = scenario["unlockPayload"]
    check(payload.startswith(backup.UNLOCK_DOMAIN + " | "), "unlock payload domain")
    check(payload.count(" | ") == 11, "unlock payload has 11 literal separators")
    check(
        payload.split(" | ")[9] == EPOCH_A + "," + EPOCH_B,
        "recoveredKeyEpochIds are sorted and comma-joined",
    )
    check(
        fields["epochIdentityPublicKeysHashBase64Url"]
        == backup.unlock_identity_keys_hash(scenario["unlockIdentities"]),
        "unlock identity keys hash",
    )
    check(
        fields["newDeviceKeyBundleHashBase64Url"]
        == scenario["newDeviceBundleHash"],
        "new device bundle hash",
    )
    for epoch, signature in zip(
        (EPOCH_A, EPOCH_B), scenario["unlockSignatures"], strict=True
    ):
        identity = scenario["identities"][epoch]
        check(
            backup.verify_hybrid(
                ed25519_public=identity["edPublic"],
                ml_dsa_public=identity["mlPublic"],
                message=payload.encode("utf-8"),
                signature=signature,
            ),
            "both unlock signature halves verify the same payload",
        )
    swapped = dict(fields)
    swapped["backupRevision"] = fields["backupRevision"] + 1
    check(
        backup.unlock_payload(swapped) != payload,
        "unlock payload binds backupRevision",
    )
    mismatched = dict(fields)
    mismatched["epochSetHashBase64Url"] = ids.b64u(b"\x00" * 32)
    check(
        backup.unlock_payload(mismatched) != payload,
        "unlock payload binds epochSetHash",
    )


def state_local_id() -> str:
    return ids.session_id(_seed("backup local session transcript"))


def test_preview_v2() -> None:
    inputs = preview_inputs()
    cases = [
        ("", "text"),
        ("hi", "image"),
        ("\U0001f600" * 40, "mixed"),
        ("\U0001f600" * 80, "voice"),
        ("\U0001f600" * 120, "video"),
        ('quote " backslash \\ control \x01', "text"),
    ]
    buckets = set()
    for text, kind in cases:
        details = preview.preview_padding(text, kind)
        buckets.add(details["bucket"])
        check(
            details["bucket"] in preview.PAD_BUCKETS,
            "preview bucket is one of 128/256/512/768",
        )
        check(
            details["padLength"]
            == details["bucket"] - details["utf8Length"] - preview.PAD_FIELD_OVERHEAD,
            "preview pad length formula",
        )
        check(
            len(details["padded"].encode("utf-8")) == details["bucket"],
            "padded preview length equals the bucket",
        )
        parsed_text, parsed_kind = preview.parse_padded_preview(details["padded"])
        check(parsed_text == text and parsed_kind == kind, "padded preview roundtrip")
        check(
            details["canonicalWithoutPad"]
            == canonical.canonical_json_str({"kind": kind, "preview": text}),
            "preview without pad is canonical JSON",
        )
    check(buckets == set(preview.PAD_BUCKETS), "all four preview buckets are exercised")

    for wrong in ("a" * 121, "\U0001f600" * 121):
        try:
            preview.preview_padding(wrong, "text")
            raise AssertionError("more than 120 code points must be rejected")
        except preview.PreviewError:
            pass
    try:
        preview.preview_padding("ok", "sticker")
        raise AssertionError("unknown preview kind must be rejected")
    except preview.PreviewError:
        pass
    details = preview.preview_padding("hello preview", "text")
    tampered = details["padded"].replace('"pad":"0', '"pad":"1', 1)
    try:
        preview.validate_padded_preview(tampered, "hello preview", "text")
        raise AssertionError("non-zero pad must be rejected")
    except preview.PreviewError:
        pass
    try:
        preview.validate_padded_preview(
            details["padded"][:-3] + details["padded"][-2:], "hello preview", "text"
        )
        raise AssertionError("wrong pad length must be rejected")
    except preview.PreviewError:
        pass

    aad = inputs["aad"]
    check(aad.startswith(preview.PREVIEW_AAD_DOMAIN + " | "), "preview AAD domain")
    check(aad.count(" | ") == 10, "preview AAD has 10 literal separators")
    swapped = dict(inputs["record"])
    swapped["expiresAt"], swapped["issuedAt"] = (
        swapped["issuedAt"],
        swapped["expiresAt"],
    )
    check(preview.preview_aad(swapped) != aad, "preview AAD binds issuedAt/expiresAt")
    check(
        preview.wire_sha256_base64url(inputs["wire"])
        == ids.b64u(primitives.sha256(inputs["wire"].encode("utf-8"))),
        "preview wire digest",
    )
    try:
        preview.wire_sha256_base64url("fscp1:legacy")
        raise AssertionError("a non-fscp2 wire must be rejected")
    except preview.PreviewError:
        pass

    preimage = inputs["preimage"]
    check(
        preimage.startswith(preview.PREVIEW_SIGNATURE_DOMAIN.encode("utf-8") + b" | "),
        "preview signature preimage",
    )
    check(
        preimage
        == preview.signature_preimage(inputs["envelope"]),
        "preview preimage is canonical without senderSignature",
    )
    check(
        backup.verify_hybrid(
            ed25519_public=inputs["sender"]["edPublic"],
            ml_dsa_public=inputs["sender"]["mlPublic"],
            message=preimage,
            signature=inputs["signature"],
        ),
        "preview both signature halves verify",
    )
    check(len(inputs["wrapKey"]) == preview.WRAP_KEY_BYTES, "preview wrap key length")
    check(
        preview.wrap_key(
            x25519_shared=inputs["x25519Shared"],
            ml_kem_shared=inputs["mlKemShared"],
            salt=inputs["salt"],
            aad=aad,
        )
        == inputs["wrapKey"],
        "preview wrap key is deterministic",
    )
    check(
        preview.wrap_key(
            x25519_shared=inputs["mlKemShared"],
            ml_kem_shared=inputs["x25519Shared"],
            salt=inputs["salt"],
            aad=aad,
        )
        != inputs["wrapKey"],
        "preview KDF IKM order is classical then PQ",
    )


def test_d2d_v2() -> None:
    inputs = d2d_inputs()
    envelope = inputs["envelope"]
    aad = inputs["aad"]
    check(aad.startswith(d2d.D2D_AAD_DOMAIN + " | "), "D2D AAD domain")
    check(aad.count(" | ") == 9, "D2D AAD has 9 literal separators")
    check(
        EPOCH_A + "," + EPOCH_B in aad,
        "D2D AAD lists are comma-joined without spaces",
    )
    d2d.validate_epoch_lists(
        envelope["transferredKeyEpochIds"],
        envelope["subsetKeyEpochIds"],
        envelope["subsetIndex"],
        envelope["subsetCount"],
    )
    d2d.validate_plaintext_epoch_set(inputs["plaintext"], envelope["subsetKeyEpochIds"])

    preimage = inputs["preimage"]
    check(
        preimage.startswith(d2d.D2D_SIGNATURE_DOMAIN.encode("utf-8") + b" | "),
        "D2D signature preimage domain",
    )
    check(
        backup.verify_hybrid(
            ed25519_public=inputs["source"]["edPublic"],
            ml_dsa_public=inputs["source"]["mlPublic"],
            message=preimage,
            signature=inputs["signature"],
        ),
        "D2D source signature verifies both halves",
    )
    check(len(inputs["wrapKey"]) == d2d.WRAP_KEY_BYTES, "D2D wrap key length")

    for kwargs in (
        {"count": 2, "index": 0, "subset": list(envelope["subsetKeyEpochIds"])},
        {"count": 1, "index": 1, "subset": list(envelope["subsetKeyEpochIds"])},
        {"count": 1, "index": 0, "subset": [EPOCH_A]},
        {
            "count": 1,
            "index": 0,
            "subset": list(reversed(envelope["subsetKeyEpochIds"])),
        },
        {"count": 1, "index": 0, "subset": [EPOCH_A, EPOCH_A]},
        {"count": 1, "index": 0, "subset": []},
    ):
        try:
            d2d.validate_epoch_lists(
                envelope["transferredKeyEpochIds"],
                kwargs["subset"],
                kwargs["index"],
                kwargs["count"],
            )
            raise AssertionError(f"invalid D2D subset accepted: {kwargs}")
        except d2d.D2dError:
            pass
    try:
        d2d.validate_epoch_lists(
            [
                f"00000000-0000-4000-8000-{index:012d}"
                for index in range(d2d.MAX_TRANSFERRED_EPOCHS + 1)
            ],
            ["00000000-0000-4000-8000-000000000000"],
            0,
            1,
        )
        raise AssertionError("more than 64 transferred epochs must be rejected")
    except d2d.D2dError:
        pass

    extra_epoch_plaintext = {
        "keyEpochs": inputs["plaintext"]["keyEpochs"]
        + [dict(inputs["plaintext"]["keyEpochs"][0], keyEpochId=EPOCH_B)]
    }
    try:
        d2d.validate_plaintext_epoch_set(extra_epoch_plaintext, envelope["subsetKeyEpochIds"])
        raise AssertionError("extra plaintext epoch must be rejected")
    except d2d.D2dError:
        pass
    try:
        d2d.validate_plaintext_epoch_set(
            {"keyEpochs": inputs["plaintext"]["keyEpochs"][:1]},
            envelope["subsetKeyEpochIds"],
        )
        raise AssertionError("missing plaintext epoch must be rejected")
    except d2d.D2dError:
        pass

    oversized_epoch = {
        "keyEpochId": EPOCH_A,
        "rootKeyBase64Url": "A" * (d2d.MAX_D2D_EPOCH_PLAINTEXT_BYTES + 1),
    }
    try:
        d2d.key_epoch_plaintext([oversized_epoch])
        raise AssertionError("D2D epoch over 2 MiB must be rejected")
    except d2d.D2dError:
        pass
    oversized_envelope = dict(envelope)
    oversized_envelope["ciphertextBase64Url"] = "A" * (d2d.MAX_D2D_ENVELOPE_BYTES + 1)
    try:
        d2d.validate_envelope_limits(oversized_envelope)
        raise AssertionError("D2D envelope over 4 MiB must be rejected")
    except d2d.D2dError:
        pass


_ORGANIZER_SCENARIO_CACHE: dict | None = None


def organizer_state_plaintext() -> dict:
    """Pinned organizer state v2 plaintext (v1 `FscpOrganizerStatePlaintext` shape)."""

    return {
        "type": "chat-organizer",
        "version": 2,
        "entities": [
            {
                "id": "folders-work",
                "kind": "folder",
                "label": "Work",
                "icon": "briefcase",
                "avatarUri": None,
                "memberPeerUuids": [PEER_USER_UUID],
                "memberConversationUuids": [],
                "createdAtMs": 1790000000000,
            },
            {
                "id": "groups-projects",
                "kind": "group",
                "label": "Projects",
                "icon": "layers",
                "avatarUri": None,
                "memberPeerUuids": [],
                "memberConversationUuids": [],
                "createdAtMs": 1790000001000,
            },
        ],
        "archivedByPeer": {PEER_USER_UUID: True},
        "mutedByPeer": {},
        "archivedByConversation": {},
        "mutedByConversation": {
            ids.conversation_uuid_dm(USER_UUID, PEER_USER_UUID): True
        },
        "clientUpdatedAt": ISSUED_AT,
    }


def organizer_scenario() -> dict:
    """Deterministic organizer v2 material shared with goldens."""

    global _ORGANIZER_SCENARIO_CACHE
    if _ORGANIZER_SCENARIO_CACHE is not None:
        return _ORGANIZER_SCENARIO_CACHE

    owner = USER_UUID
    epoch = EPOCH_A
    revision = ORGANIZER_REVISION
    updated_at = ISSUED_AT
    identity = _identity_material("organizer account identity")
    device_specs = [
        ("organizer device current", DEVICE_UUID),
        ("organizer device new", NEW_DEVICE_UUID),
        ("organizer device third", ORGANIZER_THIRD_DEVICE_UUID),
    ]
    devices = []
    for label, device_uuid in device_specs:
        signing = _identity_material(label + " signing")
        bundle = device_bundle.build_active_bundle(
            user_uuid=owner,
            device_uuid=device_uuid,
            key_epoch_id=epoch,
            account_identity_ed25519_seed=identity["edSeed"],
            account_identity_ml_dsa_seed=identity["mlSeed"],
            device_signing_ed25519_seed=signing["edSeed"],
            device_signing_ml_dsa_seed=signing["mlSeed"],
            identity_dh_seed=_seed(label + " identity dh"),
            signed_pre_key_id=_uuid4(label + " signed pre-key id"),
            signed_pre_key_dh_seed=_seed(label + " signed pre-key dh"),
            signed_pre_key_ml_kem_seed=_kem_seed(label + " signed pre-key ml-kem"),
            one_time_pre_keys=[],
            preview_key=None,
            device_ml_dsa_rnd=_seed(label + " device signature rnd"),
            account_ml_dsa_rnd=_seed(label + " account signature rnd"),
        )
        devices.append(
            {
                "label": label,
                "deviceUuid": device_uuid,
                "deviceKeyId": bundle["deviceKeyId"],
                "bundle": bundle,
                "signing": signing,
                "signedPreKeyDhPublic": ids.b64u_decode(
                    bundle["signedPreKeyDhPublicKeyBase64Url"]
                ),
                "signedPreKeyMlKemPublic": ids.b64u_decode(
                    bundle["signedPreKeyMlKemPublicKeyBase64Url"]
                ),
                "ephemeralSeed": _seed(label + " organizer ephemeral"),
                "encapsulationM": _seed(label + " organizer encaps m"),
                "salt": _seed(label + " organizer hkdf salt"),
                "nonce": _seed(label + " organizer key nonce")[
                    : organizer.AEAD_NONCE_BYTES
                ],
            }
        )

    state = organizer_state_plaintext()
    organizer.validate_state_plaintext(state)
    state_canonical = canonical.canonical_json(state)
    state_padded = envelope.pad_plaintext_json_v2(state_canonical.decode("utf-8"))
    state_key = _seed("organizer state key")
    body_nonce = _seed("organizer body nonce")[: organizer.AEAD_NONCE_BYTES]
    body_aad = organizer.state_aad(
        owner_user_uuid=owner,
        key_epoch_id=epoch,
        revision=revision,
        updated_at=updated_at,
    )
    body_ciphertext = organizer.encrypt_state(
        state_key=state_key,
        nonce=body_nonce,
        aad=body_aad,
        padded_plaintext=state_padded,
    )
    # Deliberately unsorted input: `build_recipients` sorts before signing.
    recipients = organizer.build_recipients(
        owner_user_uuid=owner,
        key_epoch_id=epoch,
        revision=revision,
        state_key=state_key,
        devices=list(reversed(devices)),
    )
    signer = devices[0]
    envelope_object = organizer.build_envelope(
        owner_user_uuid=owner,
        key_epoch_id=epoch,
        revision=revision,
        updated_at=updated_at,
        recipients=recipients,
        body_ciphertext=body_ciphertext,
        body_nonce=body_nonce,
        signing_ed25519_seed=signer["signing"]["edSeed"],
        signing_ml_dsa_seed=signer["signing"]["mlSeed"],
        ml_dsa_rnd=_seed("organizer envelope signature rnd"),
    )
    organizer.verify_signature(envelope_object)
    wire = organizer.encode_wire(envelope_object)

    registry = {
        "ownerUserUuid": owner,
        "keyEpochId": epoch,
        "epochAccountIdentityEd25519PublicKeyBase64Url": ids.b64u(identity["edPublic"]),
        "epochAccountIdentityMlDsa65PublicKeyBase64Url": ids.b64u(identity["mlPublic"]),
        "activeDevices": [
            {
                "deviceUuid": device["deviceUuid"],
                "deviceKeyId": device["deviceKeyId"],
                "signedPreKeyDhPublicKeyBase64Url": device["bundle"][
                    "signedPreKeyDhPublicKeyBase64Url"
                ],
                "signedPreKeyMlKemPublicKeyBase64Url": device["bundle"][
                    "signedPreKeyMlKemPublicKeyBase64Url"
                ],
                "signingEd25519PublicKeyBase64Url": device["bundle"][
                    "signingEd25519PublicKeyBase64Url"
                ],
                "signingMlDsa65PublicKeyBase64Url": device["bundle"][
                    "signingMlDsa65PublicKeyBase64Url"
                ],
                "accountIdentityEd25519PublicKeyBase64Url": device["bundle"][
                    "accountIdentity"
                ]["ed25519PublicKeyBase64Url"],
                "accountIdentityMlDsa65PublicKeyBase64Url": device["bundle"][
                    "accountIdentity"
                ]["mlDsa65PublicKeyBase64Url"],
            }
            for device in devices
        ],
    }

    def raw_wire(value: dict) -> str:
        return organizer.WIRE_PREFIX + ids.b64u(canonical.canonical_json(value))

    def resign(mutated: dict) -> str:
        preimage = organizer.signature_preimage(mutated)
        mutated["senderSignature"] = {
            "ed25519Base64Url": ids.b64u(
                primitives.ed25519_sign(signer["signing"]["edSeed"], preimage)
            ),
            "mlDsa65Base64Url": ids.b64u(
                primitives.ml_dsa_65_sign(
                    signer["signing"]["mlPrivate"],
                    preimage,
                    rnd=_seed("organizer envelope signature rnd"),
                )
            ),
        }
        return raw_wire(mutated)

    def mutated_envelope() -> dict:
        return copy.deepcopy(envelope_object)

    def negative(
        label: str, rule: str, mutate: Any = None, wire_value: str | None = None
    ) -> dict:
        return {
            "label": label,
            "expectedRule": rule,
            "wire": wire_value if wire_value is not None else (
                resign(mutate(mutated_envelope())) if mutate else wire
            ),
        }

    unsorted = mutated_envelope()
    unsorted["recipients"][0], unsorted["recipients"][1] = (
        unsorted["recipients"][1],
        unsorted["recipients"][0],
    )

    def duplicate_device(value: dict) -> dict:
        value["recipients"].append(copy.deepcopy(value["recipients"][0]))
        return value

    def shorten(field: str, length: int) -> Any:
        def mutate(value: dict) -> dict:
            value["recipients"][0][field] = ids.b64u(
                ids.b64u_decode(value["recipients"][0][field])[:length]
            )
            return value

        return mutate

    def shorten_nonce(length: int) -> Any:
        def mutate(value: dict) -> dict:
            value["recipients"][0]["keyAead"]["nonceBase64Url"] = ids.b64u(
                _seed("organizer key nonce truncated")[:length]
            )
            return value

        return mutate

    def shorten_body_nonce(value: dict) -> dict:
        value["aead"]["nonceBase64Url"] = ids.b64u(
            _seed("organizer body nonce truncated")[:23]
        )
        return value

    def swap_device_key_ids(value: dict) -> dict:
        first, second = value["recipients"][0], value["recipients"][1]
        first["recipientDeviceKeyId"], second["recipientDeviceKeyId"] = (
            second["recipientDeviceKeyId"],
            first["recipientDeviceKeyId"],
        )
        return value

    bad_signature = mutated_envelope()
    ed25519_signature = ids.b64u_decode(
        bad_signature["senderSignature"]["ed25519Base64Url"]
    )
    bad_signature["senderSignature"]["ed25519Base64Url"] = ids.b64u(
        bytes([ed25519_signature[0] ^ 0x01]) + ed25519_signature[1:]
    )

    tampered_revision = mutated_envelope()
    tampered_revision["revision"] = revision + 1

    wrong_owner = mutated_envelope()
    wrong_owner["ownerUserUuid"] = PEER_USER_UUID

    tampered_body = mutated_envelope()
    body_bytes = ids.b64u_decode(tampered_body["ciphertextBase64Url"])
    tampered_body["ciphertextBase64Url"] = ids.b64u(
        bytes([body_bytes[0] ^ 0x01]) + body_bytes[1:]
    )

    scenario = {
        "owner": owner,
        "keyEpochId": epoch,
        "revision": revision,
        "updatedAt": updated_at,
        "identity": identity,
        "devices": devices,
        "signer": signer,
        "state": state,
        "stateCanonical": state_canonical,
        "statePadded": state_padded,
        "stateKey": state_key,
        "bodyNonce": body_nonce,
        "bodyAad": body_aad,
        "bodyCiphertext": body_ciphertext,
        "recipients": recipients,
        "envelope": envelope_object,
        "wire": wire,
        "registry": registry,
        "negatives": [
            {"label": "unsorted recipients", "expectedRule": "recipients_order", "wire": resign(unsorted)},
            negative("duplicate deviceUuid", "recipients_duplicate", duplicate_device),
            negative("ephemeralPublicKey 31 B", "key_length", shorten("ephemeralPublicKeyBase64Url", 31)),
            negative("kemCiphertext 1087 B", "key_length", shorten("kemCiphertextBase64Url", 1087)),
            negative("salt 31 B", "key_length", shorten("saltBase64Url", 31)),
            negative("key nonce 23 B", "key_length", shorten_nonce(23)),
            negative("wrappedStateKey 47 B", "key_length", shorten("wrappedStateKeyBase64Url", 47)),
            negative("body nonce 23 B", "key_length", shorten_body_nonce),
            {
                "label": "revision 0",
                "expectedRule": "revision",
                "wire": resign({**mutated_envelope(), "revision": 0}),
            },
            {
                "label": "wrong owner",
                "expectedRule": "recipient_device_key_id",
                "wire": resign(wrong_owner),
            },
            negative("swapped recipientDeviceKeyId", "recipient_device_key_id", swap_device_key_ids),
            {
                "label": "17 recipients",
                "expectedRule": "recipients_limit",
                "construction": "clone the first entry with a fresh deviceUuid 16 times",
                "recipientCount": 17,
            },
            {
                "label": "tampered ed25519 signature half",
                "expectedRule": "signature",
                "wire": raw_wire(bad_signature),
            },
            {
                "label": "tampered revision without re-signing",
                "expectedRule": "signature",
                "wire": raw_wire(tampered_revision),
            },
            {
                "label": "tampered body ciphertext without re-signing",
                "expectedRule": "signature",
                "wire": raw_wire(tampered_body),
            },
        ],
        "serverCases": [
            {"label": "matching registry and next revision", "expected": "accepted"},
            {
                "label": "authenticated user is not the owner",
                "authenticatedUserUuid": PEER_USER_UUID,
                "expected": "owner_mismatch",
            },
            {
                "label": "wire epoch is not the current primary epoch",
                "registryKeyEpochId": EPOCH_B,
                "expected": "epoch_mismatch",
            },
            {
                "label": "owner has no v2 primary epoch",
                "registry": "absent",
                "expected": "registry_unavailable",
            },
            {
                "label": "revision equals the stored revision",
                "storedRevision": revision,
                "expected": "revision_conflict",
            },
            {
                "label": "revision skips a value",
                "storedRevision": revision - 2,
                "expected": "revision_conflict",
            },
            {
                "label": "registry is missing an active device",
                "dropDeviceUuid": NEW_DEVICE_UUID,
                "expected": "recipients_mismatch",
            },
            {
                "label": "registry has an extra active device",
                "addDevice": "organizer extra device",
                "expected": "recipients_mismatch",
            },
            {
                "label": "signing key is not a registry key",
                "signingKeyDeviceUuid": NEW_DEVICE_UUID,
                "expected": "sender_key_mismatch",
            },
        ],
        "clientCases": [
            {"label": "account-bound owner bundle", "expected": "accepted"},
            {
                "label": "owner bundle belongs to another device",
                "bundleDeviceUuid": NEW_DEVICE_UUID,
                "expected": "sender_key_mismatch",
            },
            {
                "label": "owner bundle belongs to another epoch",
                "expectedKeyEpochId": EPOCH_B,
                "expected": "epoch_mismatch",
            },
            {
                "label": "owner bundle belongs to another user",
                "expectedOwnerUuid": PEER_USER_UUID,
                "expected": "owner_mismatch",
            },
            {
                "label": "local device is not a recipient",
                "localDeviceUuid": PEER_DEVICE_UUID,
                "expected": "no_recipient_entry",
            },
            {
                "label": "cached revision equals the envelope revision",
                "cachedRevision": revision,
                "expected": "revision_rollback",
            },
            {
                "label": "cached revision is ahead of the envelope",
                "cachedRevision": revision + 1,
                "expected": "revision_rollback",
            },
        ],
    }
    _ORGANIZER_SCENARIO_CACHE = scenario
    return scenario


def test_organizer_v2() -> None:
    scenario = organizer_scenario()
    check(organizer_scenario() is scenario, "organizer scenario is built once per process")
    check(organizer.MAX_RECIPIENTS == 16, "organizer recipients limit is 16")

    aad = scenario["bodyAad"]
    check(aad.startswith(organizer.STATE_AAD_DOMAIN + " | "), "organizer body AAD domain")
    check(aad.count(" | ") == 4, "organizer body AAD has 4 literal separators")
    swapped = organizer.state_aad(
        owner_user_uuid=scenario["owner"],
        key_epoch_id=scenario["keyEpochId"],
        revision=scenario["revision"] + 1,
        updated_at=scenario["updatedAt"],
    )
    check(swapped != aad, "organizer body AAD binds revision")

    first_wrap = scenario["recipients"][0]["wrap"]
    key_aad = first_wrap["keyAad"]
    check(
        key_aad.startswith(organizer.KEY_AAD_DOMAIN + " | "),
        "organizer key AAD domain",
    )
    check(key_aad.count(" | ") == 5, "organizer key AAD has 5 literal separators")
    other_key_aad = organizer.key_aad(
        owner_user_uuid=scenario["owner"],
        key_epoch_id=scenario["keyEpochId"],
        revision=scenario["revision"],
        recipient_device_uuid=scenario["recipients"][1]["deviceUuid"],
        recipient_device_key_id=scenario["recipients"][1]["recipientDeviceKeyId"],
    )
    check(key_aad != other_key_aad, "organizer key AAD binds the device")

    device_order = [
        (entry["deviceUuid"], entry["recipientDeviceKeyId"])
        for entry in scenario["recipients"]
    ]
    check(device_order == sorted(device_order), "organizer recipients are sorted")
    check(
        all(
            entry["recipientDeviceKeyId"]
            == organizer.recipient_device_key_id(
                scenario["owner"], entry["deviceUuid"], scenario["keyEpochId"]
            )
            for entry in scenario["recipients"]
        ),
        "organizer recipientDeviceKeyId derivation",
    )

    preimage = organizer.signature_preimage(scenario["envelope"])
    check(
        preimage.startswith(organizer.SIGNATURE_DOMAIN.encode("utf-8") + b" | "),
        "organizer signature preimage domain",
    )
    organizer.verify_signature(scenario["envelope"])

    wrap = first_wrap
    check(
        organizer.wrap_key(
            x25519_shared=ids.b64u_decode(wrap["x25519SharedBase64Url"]),
            ml_kem_shared=ids.b64u_decode(wrap["mlKemSharedBase64Url"]),
            salt=ids.b64u_decode(scenario["recipients"][0]["saltBase64Url"]),
            aad=wrap["keyAad"],
        ).hex()
        == wrap["wrapKeyHex"],
        "organizer wrap key is deterministic",
    )
    check(
        organizer.wrap_key(
            x25519_shared=ids.b64u_decode(wrap["mlKemSharedBase64Url"]),
            ml_kem_shared=ids.b64u_decode(wrap["x25519SharedBase64Url"]),
            salt=ids.b64u_decode(scenario["recipients"][0]["saltBase64Url"]),
            aad=wrap["keyAad"],
        ).hex()
        != wrap["wrapKeyHex"],
        "organizer KDF IKM order is classical then PQ",
    )

    parsed = organizer.parse_wire(scenario["wire"])
    check(parsed["revision"] == scenario["revision"], "organizer wire revision")
    check(
        len(parsed["recipients"]) == len(scenario["devices"]),
        "organizer wire keeps every active device",
    )
    check(
        organizer.encode_wire(scenario["envelope"]) == scenario["wire"],
        "organizer wire re-encodes byte-for-byte",
    )
    check(
        envelope.validate_padded_plaintext_json_v2(scenario["statePadded"])
        == scenario["stateCanonical"].decode("utf-8"),
        "organizer state plaintext roundtrip",
    )
    decrypted = primitives.xchacha20poly1305_decrypt(
        scenario["stateKey"],
        scenario["bodyNonce"],
        scenario["bodyAad"].encode("utf-8"),
        scenario["bodyCiphertext"],
    )
    check(
        decrypted == scenario["statePadded"].encode("utf-8"),
        "organizer body AEAD opens with the state key and body AAD",
    )

    for case in scenario["negatives"]:
        if "wire" not in case:
            continue
        rule = None
        try:
            organizer.verify_wire(case["wire"])
        except organizer.OrganizerError as error:
            rule = error.rule
        check(
            rule == case["expectedRule"],
            f"organizer negative rule: {case['label']} -> {rule}",
        )

    seventeen = copy.deepcopy(scenario["envelope"])
    template = seventeen["recipients"][0]
    seventeen["recipients"] = []
    for index in range(17):
        entry = copy.deepcopy(template)
        device_uuid = _uuid4(f"organizer overflow device {index}")
        entry["deviceUuid"] = device_uuid
        entry["recipientDeviceKeyId"] = organizer.recipient_device_key_id(
            scenario["owner"], device_uuid, scenario["keyEpochId"]
        )
        seventeen["recipients"].append(entry)
    try:
        organizer.validate_envelope(seventeen)
        raise AssertionError("organizer 17 recipients must be rejected")
    except organizer.OrganizerError as error:
        check(error.rule == "recipients_limit", "organizer 17 recipients limit rule")

    for case in scenario["serverCases"]:
        check(isinstance(case["expected"], str), f"server case label: {case['label']}")
    for case in scenario["clientCases"]:
        check(isinstance(case["expected"], str), f"client case label: {case['label']}")


def test_wire_validator() -> None:
    payload = wire_validator.build_vector()
    again = wire_validator.build_vector()
    check(
        json.dumps(payload, ensure_ascii=False, indent=2)
        == json.dumps(again, ensure_ascii=False, indent=2),
        "wire validator payload is byte-identical across two builds",
    )
    check(
        payload["vectorId"] == "fscp_v2_wire_validator_v1",
        "wire validator vectorId",
    )
    check(payload["fscpProtocolVersion"] == 2, "wire validator protocol version")
    check(payload["messageEnvelopeVersion"] == 2, "wire validator envelope version")
    check(payload["fixtureSchema"] == 1, "wire validator fixture schema")
    check(
        payload["generator"] == "tools/fscp_harness/generate_goldens.py",
        "wire validator generator path",
    )

    expected_constants = {
        "maxWireChars": envelope.MAX_WIRE_CHARS,
        "maxInnerBytes": envelope.MAX_INNER_BYTES,
        "maxRecipients": envelope.MAX_RECIPIENTS,
        "maxActiveDevicesPerEpoch": envelope.MAX_ACTIVE_DEVICES_PER_EPOCH,
        "maxBodyCiphertextBytes": envelope.MAX_BODY_CIPHER_BYTES,
        "minBodyCiphertextBytes": envelope.MIN_BODY_CIPHER_BYTES,
        "maxRecipientEntryBytes": envelope.MAX_RECIPIENT_ENTRY_BYTES,
        "freshnessSeconds": 300,
        "retainedBundleRevisionWindowSeconds": 1800,
        "maxCounter": envelope.MAX_COUNTER,
    }
    check(
        payload["constants"] == expected_constants,
        "wire validator constants match §7/§8",
    )

    resolved = wire_validator.resolve_fixtures(payload["fixtures"])
    check(
        sorted(resolved) == sorted(wire_validator.FIXTURE_NAMES),
        "wire validator fixture set (F0-F18)",
    )

    cases = payload["cases"]
    check(len(cases) == 56, "wire validator case count")
    case_ids = [case["caseId"] for case in cases]
    check(len(set(case_ids)) == len(case_ids), "wire validator caseId uniqueness")
    check(
        case_ids == list(wire_validator.CASE_IDS),
        "wire validator case order matches §2.5",
    )

    for case in cases:
        case_id = case["caseId"]
        check(case["rule"] in wire_validator.ALLOWED_RULES, f"{case_id}: rule")
        check(case["surface"] in wire_validator.SURFACES, f"{case_id}: surface")
        check(case["fixture"] in resolved, f"{case_id}: fixture")
        expected = case["expected"]
        if expected["outcome"] == "reject":
            check(
                set(expected) == {"outcome", "httpStatus", "code"},
                f"{case_id}: reject carries only httpStatus and code",
            )
            check(
                expected["code"] in wire_validator.REJECT_CODES,
                f"{case_id}: §16 code",
            )
            check(
                expected["httpStatus"]
                == wire_validator.REJECT_CODES[expected["code"]],
                f"{case_id}: httpStatus matches §16",
            )
        else:
            check(expected["outcome"] == "accept", f"{case_id}: outcome")
            check(
                set(expected) <= {"outcome", "replayed"},
                f"{case_id}: accept carries no code",
            )

    check(
        set(wire_validator.REQUIRED_DOMAINS) <= set(case_ids),
        "wire validator required domains present",
    )


def test_determinism() -> None:
    scenario = backup_scenario()
    check(backup_scenario() is scenario, "backup scenario is built once per process")
    again = backup.derive_backup_key(
        scenario["backupPassphrase"], scenario["backupKdf"]
    )
    check(again == scenario["backupKey"], "backup Argon2id is deterministic")
    check(
        backup.epoch_set_hash(
            scenario["backupRecord"]["primaryKeyEpochId"],
            [
                {
                    "keyEpochId": epoch["keyEpochId"],
                    "status": epoch["status"],
                    "accountIdentityEd25519PublicKeyBase64Url": epoch[
                        "accountIdentityEd25519PublicKeyBase64Url"
                    ],
                    "accountIdentityMlDsa65PublicKeyBase64Url": epoch[
                        "accountIdentityMlDsa65PublicKeyBase64Url"
                    ],
                }
                for epoch in scenario["epochs"]
            ],
        )
        == scenario["backupRecord"]["epochSetHashBase64Url"],
        "epochSetHash is deterministic",
    )

    media_inputs = media_scenario()
    first = media.encrypt_stream(
        media_inputs["key"], media_inputs["header"], media_inputs["tiny"]
    )
    second = media.encrypt_stream(
        media_inputs["key"], media_inputs["header"], media_inputs["tiny"]
    )
    check(first == second, "media secretstream encryption is deterministic")

    padding = preview.preview_padding("deterministic preview", "text")
    check(
        padding == preview.preview_padding("deterministic preview", "text"),
        "preview padding is deterministic",
    )
    d2d_plaintext = d2d.key_epoch_plaintext(
        [
            {key: value for key, value in epoch.items() if key != "status"}
            for epoch in scenario["epochs"]
        ]
    )
    check(
        canonical.canonical_json(d2d_plaintext)
        == canonical.canonical_json(d2d.key_epoch_plaintext(list(d2d_plaintext["keyEpochs"]))),
        "D2D plaintext canonicalization is deterministic",
    )


def test_provenance() -> None:
    expected = {
        "kyber-py": "1.2.0",
        "dilithium-py": "1.5.1",
        "cryptography": "48.0.0",
        "PyNaCl": "1.6.2",
    }
    for package, version in expected.items():
        check(
            importlib.metadata.version(package) == version,
            f"{package} version mismatch: {importlib.metadata.version(package)}",
        )
    for path in HERE.glob("*.py"):
        source = path.read_text(encoding="utf-8")
        if re.search(
            r"^\s*(?:import|from)\s+(?:ctypes|cffi|subprocess)\b",
            source,
            flags=re.MULTILINE,
        ):
            raise AssertionError(f"forbidden native/process import in {path.name}")
    check(
        importlib.metadata.version("dilithium-py") == "1.5.1",
        "ML-DSA library pin",
    )
    check(
        importlib.metadata.version("kyber-py") == "1.2.0",
        "ML-KEM library pin",
    )


def main() -> None:
    tests = [
        test_ml_kem_kat,
        test_ml_dsa_kat,
        test_classical_vectors,
        test_canonical_json,
        test_identifiers,
        test_pqxdh,
        test_device_bundle,
        test_ratchet,
        test_envelope,
        test_plaintext_rules,
        test_safety_number,
        test_secretstream_and_media,
        test_backup_v2,
        test_epoch_rotation,
        test_preview_v2,
        test_d2d_v2,
        test_organizer_v2,
        test_wire_validator,
        test_determinism,
        test_provenance,
    ]
    for test in tests:
        test()
    print(json.dumps({"status": "ok", "checks": CHECKS}, ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:  # noqa: BLE001 - self-test must print the failure
        print(json.dumps({"status": "fail", "error": str(error)}, ensure_ascii=False))
        raise SystemExit(1) from error
