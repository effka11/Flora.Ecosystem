"""Self-test for the independent FCS-2 Python harness.

Run:
    python tools/fscp_harness/self_test.py

The test covers FIPS 203/204 KATs, RFC 7748/8032/5869/9106 vectors, XChaCha20-Poly1305,
canonical JSON, FCS-2 identifiers, PQXDH (with and without OPK), device-bundle signatures,
and Double Ratchet KDF. It must pass before ``generate_goldens.py`` is allowed to run.
"""

from __future__ import annotations

import hashlib
import importlib.metadata
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import canonical  # noqa: E402
import device_bundle  # noqa: E402
import ids  # noqa: E402
import pqxdh  # noqa: E402
import primitives  # noqa: E402
import ratchet  # noqa: E402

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
