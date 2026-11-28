"""Generate FCS-2 byte goldens from the independent harness.

Run:
    python tools/fscp_harness/generate_goldens.py

The self-test runs first; goldens are written only when it passes.
"""

from __future__ import annotations

import json
import copy
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import canonical  # noqa: E402
import device_bundle  # noqa: E402
import envelope  # noqa: E402
import ids  # noqa: E402
import pqxdh  # noqa: E402
import ratchet  # noqa: E402
import safety_number  # noqa: E402
import self_test  # noqa: E402


def _hex(value: bytes) -> str:
    return value.hex()


def _b64u(value: bytes) -> str:
    return ids.b64u(value)


def _provenance() -> dict:
    return {
        "harness": "tools/fscp_harness",
        "status": "independent test-only Python reference",
        "pqLibraries": {
            "mlKem": {
                "package": "kyber-py",
                "version": "1.2.0",
                "license": "MIT OR Apache-2.0",
                "upstream": "https://github.com/GiacomoPope/kyber-py",
                "commit": "897923667b2fa80afcf910fc8c1825dddf54a97d",
            },
            "mlDsa": {
                "package": "dilithium-py",
                "version": "1.5.1",
                "license": "MIT",
                "upstream": "https://github.com/GiacomoPope/dilithium-py",
                "commit": "23cb5ee9dd7fa15d9e3c17527e7964c58f3cc549",
            },
        },
        "classicalLibraries": {
            "cryptography": "48.0.0",
            "PyNaCl": "1.6.2",
        },
        "kat": {
            "source": "NIST ACVP-Server FIPS 203/204 sample vectors",
            "files": ["kat/ml_kem_768.json", "kat/ml_dsa_65.json"],
        },
    }


def _write(name: str, payload: dict) -> None:
    path = HERE / "goldens" / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(f"wrote {path}")


def generate_ids() -> None:
    user = "11111111-1111-4111-8111-111111111111"
    device = "22222222-2222-4222-8222-222222222222"
    epoch = "33333333-3333-4333-8333-333333333333"
    other = "44444444-4444-4444-8444-444444444444"
    _write(
        "ids_v2.json",
        {
            "vector": "fscp_v2_ids",
            "spec": "documents/security/fscp_v2.md §3.2, §4, §7.6, §8",
            "provenance": _provenance(),
            "inputs": {
                "userUuid": user,
                "deviceUuid": device,
                "keyEpochId": epoch,
                "otherUserUuid": other,
            },
            "deviceKeyId": ids.device_key_id(user, device, epoch),
            "conversationUuidDm": ids.conversation_uuid_dm(user, other),
            "conversationUuidDmReversed": ids.conversation_uuid_dm(other, user),
            "sessionIdForTranscriptHex": ids.session_id(bytes.fromhex("00" * 32)),
        },
    )


def _pqxdh_payload(use_opk: bool) -> dict:
    result = pqxdh.derive_handshake(**self_test._pqxdh_inputs(use_opk))
    inputs = self_test._pqxdh_inputs(use_opk)
    public = result["public"]
    return {
        "oneTimePreKeyUsed": use_opk,
        "inputs": {
            **{
                key: value
                for key, value in inputs.items()
                if isinstance(value, str) or value is None
            },
            **{
                key: _b64u(value)
                for key, value in inputs.items()
                if isinstance(value, bytes)
            },
        },
        "public": {
            key: (_b64u(value) if isinstance(value, bytes) else value)
            for key, value in public.items()
        },
        "initiator": {
            key: (_b64u(value) if isinstance(value, bytes) else value)
            for key, value in result["initiator"].items()
        },
        "responder": {
            key: (_b64u(value) if isinstance(value, bytes) else value)
            for key, value in result["responder"].items()
        },
    }


def generate_pqxdh() -> None:
    _write(
        "pqxdh_v2.json",
        {
            "vector": "fscp_v2_pqxdh_transcript",
            "spec": "documents/security/fscp_v2.md §4, §8, §17",
            "provenance": _provenance(),
            "withOneTimePreKey": _pqxdh_payload(True),
            "withoutOneTimePreKey": _pqxdh_payload(False),
        },
    )


def generate_device_bundle() -> None:
    one_time_pre_key = {
        "preKeyId": "66666666-6666-4666-8666-666666666666",
        "dhSeed": self_test._seed("device one-time pre-key dh"),
        "mlKemSeed": self_test._kem_seed("device one-time pre-key ml-kem"),
    }
    published = device_bundle.build_active_bundle(
        **self_test._bundle_inputs([one_time_pre_key])
    )
    envelope_copy = device_bundle.build_active_bundle(
        **self_test._bundle_inputs([])
    )
    device_bundle.verify_active_bundle(published)
    device_bundle.verify_active_bundle(envelope_copy)
    _write(
        "device_bundle_v2.json",
        {
            "vector": "fscp_v2_device_bundle_signature",
            "spec": "documents/security/fscp_v2.md §3.2, §8, §17",
            "provenance": _provenance(),
            "publishedActiveBundle": published,
            "publishedActiveBundlePreimageBase64Url": _b64u(
                device_bundle.bundle_preimage(published)
            ),
            "publishedActiveBundlePreimageSha256Hex": _hex(
                self_test.primitives.sha256(
                    device_bundle.bundle_preimage(published)
                )
            ),
            "envelopeCopyBundle": envelope_copy,
            "envelopeCopyPreimageBase64Url": _b64u(
                device_bundle.bundle_preimage(envelope_copy)
            ),
            "envelopeCopyPreimageSha256Hex": _hex(
                self_test.primitives.sha256(
                    device_bundle.bundle_preimage(envelope_copy)
                )
            ),
            "verification": {
                "publishedActiveBundle": "ok",
                "envelopeCopyBundle": "ok",
                "previewKey": "null",
                "publishedOneTimePreKeyCount": len(
                    published["oneTimePreKeys"]
                ),
                "envelopeOneTimePreKeyCount": len(
                    envelope_copy["oneTimePreKeys"]
                ),
            },
        },
    )


def generate_ratchet() -> None:
    root_key = b"\x11" * 32
    dh_out = b"\x22" * 32
    next_root, chain_key = ratchet.kdf_rk(root_key, dh_out)
    message_keys, final_chain = ratchet.derive_chain(chain_key, 3)
    next_root_2, chain_key_2 = ratchet.kdf_rk(next_root, b"\x33" * 32)
    _write(
        "ratchet_v2.json",
        {
            "vector": "fscp_v2_ratchet_kdf",
            "spec": "documents/security/fscp_v2.md §5.1",
            "provenance": _provenance(),
            "inputs": {
                "rootKeyHex": _hex(root_key),
                "dhOutHex": _hex(dh_out),
                "rekeyDhOutHex": _hex(b"\x33" * 32),
            },
            "initialKdf": {
                "nextRootKeyHex": _hex(next_root),
                "chainKeyHex": _hex(chain_key),
            },
            "chain": {
                "messageKeysHex": [_hex(key) for key in message_keys],
                "finalChainKeyHex": _hex(final_chain),
            },
            "rekey": {
                "nextRootKeyHex": _hex(next_root_2),
                "chainKeyHex": _hex(chain_key_2),
            },
        },
    )


def _wire(value):
    if isinstance(value, bytes):
        return _b64u(value)
    if isinstance(value, dict):
        return {key: _wire(item) for key, item in value.items()}
    if isinstance(value, list):
        return [_wire(item) for item in value]
    return value


def _envelope_section(built, inputs) -> dict:
    details = built["details"]
    return {
        "inputs": _wire(inputs),
        "plaintextJson": details["plaintextJson"],
        "paddedPlaintextBase64Url": _b64u(
            details["paddedPlaintext"].encode("utf-8")
        ),
        "padding": details["padding"],
        "bodyAad": details["bodyAad"],
        "bodyAeadNonceBase64Url": details["bodyAeadNonceBase64Url"],
        "bodyCiphertextBase64Url": details["bodyCiphertextBase64Url"],
        "bodyCiphertextBytes": details["bodyCiphertextBytes"],
        "recipients": details["recipients"],
        "senderSigningPublicKey": built["envelope"]["senderSigningPublicKey"],
        "canonicalWithoutSignatureBase64Url": _b64u(
            built["canonicalWithoutSignature"]
        ),
        "signaturePreimageBase64Url": _b64u(built["signaturePreimage"]),
        "senderSignature": built["envelope"]["senderSignature"],
        "canonicalFullBase64Url": _b64u(built["canonicalFull"]),
        "envelope": built["envelope"],
        "wire": built["wire"],
        "wireSha256Hex": self_test.primitives.sha256(
            built["canonicalFull"]
        ).hex(),
        "sizes": {
            "recipients": len(built["envelope"]["recipients"]),
            "innerJsonBytes": details["innerJsonBytes"],
            "wireChars": details["wireChars"],
        },
    }


def _build_envelope_message(inputs, policy, with_handshake: bool):
    recipients = [
        {
            **item,
            "handshake": item["handshake"] if with_handshake else None,
        }
        for item in copy.deepcopy(inputs["recipients"])
    ]
    return envelope.build_envelope(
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
        recipients=recipients,
        sender_signing_ed25519_seed=inputs["senderSigningEd25519Seed"],
        sender_signing_ml_dsa_seed=inputs["senderSigningMlDsaSeed"],
        sender_signing_ml_dsa_rnd=inputs["senderSigningMlDsaRnd"],
        sender_device_key_bundle=inputs["senderBundle"] if with_handshake else None,
        policy=policy,
        frank_tag=inputs["frankTag"],
    )


def _ratchet_state_section() -> dict:
    root_key = self_test._seed("state root key")
    local_secret = self_test._seed("state local dh")
    remote_public = self_test.primitives.x25519_public_key(
        self_test._seed("state remote dh")
    )
    dh_out = self_test.primitives.x25519_shared_secret(local_secret, remote_public)
    root_after, chain_key = ratchet.kdf_rk(root_key, dh_out)
    message_keys, final_chain = ratchet.derive_chain(chain_key, 2)
    state = {
        "version": 2,
        "sessionIdBase64Url": ids.session_id(self_test._seed("state transcript")),
        "initiatorDeviceUuid": "22222222-2222-4222-8222-222222222222",
        "initiatorKeyEpochId": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        "responderKeyEpochId": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        "rootKey": _b64u(root_after),
        "dhSelfPrivate": _b64u(local_secret),
        "dhSelfPublic": _b64u(
            self_test.primitives.x25519_public_key(local_secret)
        ),
        "dhPeerPublic": _b64u(remote_public),
        "sendChainKey": _b64u(final_chain),
        "recvChainKey": None,
        "sendN": 2,
        "recvN": 0,
        "pn": 0,
        "skipped": [],
    }
    canonical_state = canonical.canonical_json(state)
    return {
        "inputs": {
            "rootKeyBase64Url": _b64u(root_key),
            "dhSelfPrivateBase64Url": _b64u(local_secret),
            "dhPeerPublicBase64Url": _b64u(remote_public),
            "ownDeviceUuid": state["initiatorDeviceUuid"],
        },
        "expectedMessageKeysHex": [key.hex() for key in message_keys],
        "state": state,
        "canonicalJsonBase64Url": _b64u(canonical_state),
        "canonicalJsonBytes": len(canonical_state),
        "ratchetStateBase64Url": _b64u(canonical_state),
    }


def generate_envelope() -> None:
    inputs = self_test._envelope_inputs()
    policy = self_test._envelope_policy()
    message = _build_envelope_message(inputs, policy, with_handshake=True)
    acknowledged = _build_envelope_message(inputs, policy, with_handshake=False)
    padded = message["details"]["paddedPlaintext"]
    padding_negatives = [
        {
            "label": "one zero removed",
            "paddedBase64Url": _b64u((padded[:-3] + padded[-2:]).encode("utf-8")),
            "expected": "non_canonical_padding",
        },
        {
            "label": "non-zero pad value",
            "paddedBase64Url": _b64u(
                padded.replace('"pad":"0', '"pad":"1', 1).encode("utf-8")
            ),
            "expected": "non_canonical_padding",
        },
        {
            "label": "missing pad field",
            "paddedBase64Url": _b64u(
                (padded[: padded.rfind(',"pad"')] + "}").encode("utf-8")
            ),
            "expected": "non_canonical_padding",
        },
    ]
    _write(
        "envelope_v2.json",
        {
            "vector": "fscp_v2_message_transcript",
            "spec": "documents/security/fscp_v2.md §5.2, §6.1–§6.5, §7.8, §8, §18",
            "provenance": _provenance(),
            "message": _envelope_section(message, inputs),
            "messageAcknowledged": _envelope_section(acknowledged, inputs),
            "recipientPolicy": {
                "limits": {
                    "maxRecipients": envelope.MAX_RECIPIENTS,
                    "maxActiveDevicesPerEpoch": envelope.MAX_ACTIVE_DEVICES_PER_EPOCH,
                    "maxRecipientEntryBytes": envelope.MAX_RECIPIENT_ENTRY_BYTES,
                    "maxBodyCiphertextBytes": envelope.MAX_BODY_CIPHER_BYTES,
                    "maxInnerBytes": envelope.MAX_INNER_BYTES,
                    "maxWireChars": envelope.MAX_WIRE_CHARS,
                },
                "cases": _wire(self_test._recipient_policy_cases()),
            },
            "ratchetState": _ratchet_state_section(),
            "paddingNegatives": padding_negatives,
            "paddingBoundaries": envelope.padding_boundary_cases(),
            "plaintextNegatives": _wire(
                envelope.message_plaintext_negative_cases()
            ),
        },
    )


def generate_safety_number() -> None:
    inputs = self_test._safety_number_inputs()
    identities = [inputs["alice"], inputs["bob"]]
    forward = safety_number.safety_number_v2(inputs["conversationUuid"], identities)
    reversed_result = safety_number.safety_number_v2(
        inputs["conversationUuid"], list(reversed(identities))
    )
    epoch_swapped = [
        {**inputs["alice"], "keyEpochId": inputs["bob"]["keyEpochId"]},
        inputs["bob"],
    ]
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
    _write(
        "safety_number_v2.json",
        {
            "vector": "fscp_v2_safety_number",
            "spec": "documents/security/fscp_v2.md §8, §9",
            "provenance": _provenance(),
            "inputs": {
                "conversationUuid": inputs["conversationUuid"],
                "identities": _wire(identities),
            },
            "preimage": forward["preimage"],
            "safetyNumber": forward["safetyNumber"],
            "reversed": {
                "preimage": reversed_result["preimage"],
                "safetyNumber": reversed_result["safetyNumber"],
            },
            "negatives": {
                "oneEpochForBoth": {
                    "identities": _wire(epoch_swapped),
                    "preimage": safety_number.safety_number_v2(
                        inputs["conversationUuid"], epoch_swapped
                    )["preimage"],
                    "safetyNumber": safety_number.safety_number_v2(
                        inputs["conversationUuid"], epoch_swapped
                    )["safetyNumber"],
                },
                "keysSwappedAcrossIdentities": {
                    "identities": _wire(keys_swapped),
                    "preimage": safety_number.safety_number_v2(
                        inputs["conversationUuid"], keys_swapped
                    )["preimage"],
                    "safetyNumber": safety_number.safety_number_v2(
                        inputs["conversationUuid"], keys_swapped
                    )["safetyNumber"],
                },
            },
        },
    )


def generate_canonical() -> None:
    cases = [
        {"input": {"b": 2, "a": 1}, "canonical": canonical.canonical_json_str({"b": 2, "a": 1})},
        {
            "input": {"z": [3, 1], "a": None},
            "canonical": canonical.canonical_json_str({"z": [3, 1], "a": None}),
        },
        {
            "input": {"s": "\x00\n/é😀"},
            "canonical": canonical.canonical_json_str({"s": "\x00\n/é😀"}),
        },
        {
            "input": {"\U0001F600": 1, "\uFFFF": 2},
            "canonical": canonical.canonical_json_str({"\U0001F600": 1, "\uFFFF": 2}),
        },
        {"input": {"n": -1}, "canonical": canonical.canonical_json_str({"n": -1})},
    ]
    _write(
        "canonical_v2.json",
        {
            "vector": "fscp_v2_canonical_json",
            "spec": "documents/security/fscp_v2.md §8",
            "provenance": _provenance(),
            "cases": cases,
        },
    )


def main() -> None:
    self_test.main()
    generate_ids()
    generate_pqxdh()
    generate_device_bundle()
    generate_ratchet()
    generate_canonical()
    generate_envelope()
    generate_safety_number()


if __name__ == "__main__":
    try:
        main()
    except Exception as error:  # noqa: BLE001 - golden generation must fail loudly
        print(json.dumps({"status": "fail", "error": str(error)}, ensure_ascii=False))
        raise SystemExit(1) from error
