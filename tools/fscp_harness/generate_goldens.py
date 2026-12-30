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
import backup  # noqa: E402
import d2d  # noqa: E402
import device_bundle  # noqa: E402
import envelope  # noqa: E402
import ids  # noqa: E402
import media  # noqa: E402
import organizer  # noqa: E402
import preview  # noqa: E402
import pqxdh  # noqa: E402
import primitives  # noqa: E402
import ratchet  # noqa: E402
import safety_number  # noqa: E402
import secretstream  # noqa: E402
import self_test  # noqa: E402
import wire_validator  # noqa: E402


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


def generate_backup() -> None:
    scenario = self_test.backup_scenario()
    record = scenario["backupRecord"]
    recovery = scenario["recoveryRecord"]
    epochs = scenario["epochs"]
    commitment = backup.epoch_set_commitment(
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
            for epoch in epochs
        ],
    )
    decomposed_passphrase = "backup passphra\u0065\u0301se — exact UTF-8, no NFC"
    decomposed_key = backup.derive_backup_key(
        decomposed_passphrase, scenario["backupKdf"]
    )
    account_password_key = backup.derive_backup_key(
        self_test.ACCOUNT_PASSWORD_FIXTURE, scenario["backupKdf"]
    )
    swapped_hash = {
        **record,
        "epochSetHashBase64Url": _b64u(b"\x00" * 32),
    }
    swapped_revision = {**record, "backupRevision": record["backupRevision"] + 1}
    _write(
        "backup_v2.json",
        {
            "vector": "fscp_v2_backup",
            "spec": "documents/security/fscp_v2.md §8, §10.1–§10.3, §17",
            "provenance": _provenance(),
            "kdfInputs": {
                "backupPassphrase": self_test.BACKUP_PASSPHRASE,
                "backupPassphraseBase64Url": _b64u(
                    backup.backup_kdf_input(self_test.BACKUP_PASSPHRASE)
                ),
                "decomposedPassphraseBase64Url": _b64u(
                    backup.backup_kdf_input(decomposed_passphrase)
                ),
                "accountPasswordFixtureBase64Url": _b64u(
                    backup.backup_kdf_input(self_test.ACCOUNT_PASSWORD_FIXTURE)
                ),
                "backupKeyHex": _hex(scenario["backupKey"]),
                "decomposedPassphraseKeyHex": _hex(decomposed_key),
                "accountPasswordKeyHex": _hex(account_password_key),
                "recoveryPhrase": scenario["recoveryPhrase"],
                "normalizedRecoveryPhrase": scenario["normalizedPhrase"],
                "recoveryKdfInputBase64Url": _b64u(
                    backup.recovery_kdf_input(scenario["recoveryPhrase"])
                ),
                "recoveryKeyHex": _hex(scenario["recoveryKey"]),
                "normalizationCases": [
                    {
                        "input": "  CAF\u00c9\t au\n LAIT ",
                        "normalized": backup.normalize_recovery_phrase(
                            "  CAF\u00c9\t au\n LAIT "
                        ),
                    },
                    {
                        "input": "cafe\u0301  AU lait",
                        "normalized": backup.normalize_recovery_phrase("cafe\u0301  AU lait"),
                    },
                ],
            },
            "backup": {
                "record": _wire(record),
                "aad": backup.backup_aad(record),
                "ciphertextBytes": len(ids.b64u_decode(record["ciphertextBase64Url"])),
                "outerCanonicalBytes": len(canonical.canonical_json(record)),
            },
            "recovery": {
                "record": _wire(recovery),
                "aad": backup.recovery_aad(recovery),
            },
            "plaintext": {
                "object": _wire(scenario["plaintext"]),
                "canonicalBase64Url": _b64u(scenario["plaintextCanonical"]),
                "canonicalSha256Hex": primitives.sha256(
                    scenario["plaintextCanonical"]
                ).hex(),
            },
            "epochSetCommitment": {
                "object": commitment,
                "canonicalBase64Url": _b64u(canonical.canonical_json(commitment)),
                "hashBase64Url": record["epochSetHashBase64Url"],
            },
            "unlockComplete": {
                "fields": scenario["unlockFields"],
                "payload": scenario["unlockPayload"],
                "payloadBase64Url": _b64u(
                    scenario["unlockPayload"].encode("utf-8")
                ),
                "epochIdentityPublicKeys": scenario["unlockIdentities"],
                "epochIdentityPublicKeysHashBase64Url": scenario[
                    "unlockIdentityHash"
                ],
                "newDeviceKeyBundleCanonicalBase64Url": _b64u(
                    canonical.canonical_json(scenario["newDeviceBundle"])
                ),
                "newDeviceKeyBundleHashBase64Url": scenario[
                    "newDeviceBundleHash"
                ],
                "epochUnlockSignatures": scenario["unlockSignatures"],
                "epochUnlockPublicKeys": {
                    epoch: {
                        "ed25519Base64Url": _b64u(
                            scenario["identities"][epoch]["edPublic"]
                        ),
                        "mlDsa65Base64Url": _b64u(
                            scenario["identities"][epoch]["mlPublic"]
                        ),
                    }
                    for epoch in (self_test.EPOCH_A, self_test.EPOCH_B)
                },
            },
            "limits": {
                "maxBackupBytes": backup.MAX_BACKUP_BYTES,
                "maxBackupPlaintextBytes": backup.MAX_BACKUP_PLAINTEXT_BYTES,
                "maxBackupEpochBytes": backup.MAX_BACKUP_EPOCH_BYTES,
                "maxSessionStateBytes": backup.MAX_SESSION_STATE_BYTES,
                "maxSessionsPerEpoch": backup.MAX_SESSIONS_PER_EPOCH,
                "maxSkippedKeys": backup.MAX_SKIPPED_KEYS,
                "backupKdfMinimums": backup.BACKUP_KDF_MIN,
                "recoveryKdfMinimums": backup.RECOVERY_KDF_MIN,
            },
            "negatives": [
                {
                    "label": "kdf below the v2 minimum",
                    "expected": "kdf_not_allowed",
                },
                {
                    "label": "aead downgrade",
                    "expected": "kdf_not_allowed",
                },
                {
                    "label": "backup revision swapped",
                    "aad": backup.backup_aad(swapped_revision),
                    "expected": "aad_mismatch",
                },
                {
                    "label": "epochSetHash swapped",
                    "aad": backup.backup_aad(swapped_hash),
                    "expected": "aad_mismatch",
                },
                {
                    "label": "unknown wordlist id",
                    "expected": "wordlist_aad_mismatch",
                },
                {
                    "label": "wrong wordlist wordsCount",
                    "expected": "wordlist_aad_mismatch",
                },
                {
                    "label": "v1 backup version",
                    "expected": "key_backup.unsupported_version",
                },
                {
                    "label": "recovery revision swapped",
                    "aad": backup.recovery_aad(
                        {**recovery, "recoveryRevision": recovery["recoveryRevision"] + 1}
                    ),
                    "expected": "aad_mismatch",
                },
            ],
        },
    )


def generate_media() -> None:
    scenario = self_test.media_scenario()
    tiny = scenario["tiny"]
    multi = scenario["multi"]
    lengths = media.chunk_lengths(len(multi))
    chunks = []
    offset = secretstream.HEADER_BYTES
    for length in lengths:
        chunk = scenario["multiStream"][offset : offset + length + secretstream.ABYTES]
        chunks.append(
            {
                "plaintextLength": length,
                "ciphertextLength": len(chunk),
                "sha256Hex": primitives.sha256(chunk).hex(),
            }
        )
        offset += len(chunk)
    block = media.media_encryption_block(
        kind="image",
        key=scenario["key"],
        header=scenario["header"],
        size=123456,
    )
    negative_blocks = []
    for wrong in (65535, 65537, 0):
        negative_blocks.append(
            {
                "label": f"chunkSize {wrong}",
                "block": {**block, "chunkSize": wrong},
                "expected": "malformed_plaintext",
            }
        )
    for kind, cap in media.KIND_CAPS.items():
        negative_blocks.append(
            {
                "label": f"{kind} stream over cap",
                "block": {
                    **block,
                    "size": media.max_plaintext_size(cap) + 1,
                },
                "expected": "malformed_plaintext",
            }
        )
    _write(
        "media_v2.json",
        {
            "vector": "fscp_v2_media_plaintext",
            "spec": "documents/security/fscp_v2.md §2, §11, §17",
            "provenance": _provenance(),
            "constants": {
                "chunkSize": media.CHUNK_SIZE,
                "headerBytes": media.HEADER_BYTES,
                "chunkOverheadBytes": media.CHUNK_OVERHEAD,
                "algorithm": media.ALGORITHM,
                "encryptionVersion": media.ENCRYPTION_VERSION,
            },
            "keyBytesBase64Url": _b64u(scenario["key"]),
            "headerBase64Url": _b64u(scenario["header"]),
            "formula": "24 + size + 17 * max(1, ceil(size / 65536))",
            "sizes": [
                {
                    "size": size,
                    "chunks": media.chunk_count(size),
                    "streamLength": media.stream_length(size),
                }
                for size in (0, 1, 65536, 65537, 131072, 150000)
            ],
            "kindLimits": media.kind_limits(),
            "tiny": {
                "plaintextBase64Url": _b64u(tiny),
                "streamBase64Url": _b64u(scenario["tinyStream"]),
                "streamLength": len(scenario["tinyStream"]),
            },
            "multiChunk": {
                "plaintextRule": "byte = (index * 37 + 11) mod 256",
                "plaintextLength": len(multi),
                "streamLength": len(scenario["multiStream"]),
                "streamSha256Hex": primitives.sha256(scenario["multiStream"]).hex(),
                "chunks": chunks,
            },
            "encryptionBlock": {
                "kind": "image",
                "block": block,
                "canonicalBase64Url": _b64u(canonical.canonical_json(block)),
                "canonicalSha256Hex": primitives.sha256(
                    canonical.canonical_json(block)
                ).hex(),
            },
            "negativeBlocks": negative_blocks,
            "streamLengthNegatives": media.stream_length_negative_cases(),
        },
    )


def generate_preview() -> None:
    inputs = self_test.preview_inputs()
    cases = [
        ("", "text"),
        ("hi", "image"),
        ("\U0001f600" * 40, "mixed"),
        ("\U0001f600" * 80, "voice"),
        ("\U0001f600" * 120, "video"),
        ('quote " backslash \\ control \x01', "text"),
    ]
    bucket_cases = []
    for text, kind in cases:
        details = preview.preview_padding(text, kind)
        bucket_cases.append(
            {
                "preview": text,
                "kind": kind,
                "utf8Length": details["utf8Length"],
                "withOverhead": details["withOverhead"],
                "bucket": details["bucket"],
                "padLength": details["padLength"],
                "canonicalWithoutPadBase64Url": _b64u(
                    details["canonicalWithoutPad"].encode("utf-8")
                ),
                "paddedBase64Url": _b64u(details["padded"].encode("utf-8")),
            }
        )
    _write(
        "preview_v2.json",
        {
            "vector": "fscp_v2_preview_pad",
            "spec": "documents/security/fscp_v2.md §8, §14, §17",
            "provenance": _provenance(),
            "padBuckets": list(preview.PAD_BUCKETS),
            "padFieldOverhead": preview.PAD_FIELD_OVERHEAD,
            "maxPreviewCodePoints": preview.MAX_PREVIEW_CODE_POINTS,
            "wrapKeyBytes": preview.WRAP_KEY_BYTES,
            "bucketCases": bucket_cases,
            "plaintext": {
                "note": (
                    "The pad field is appended before the closing brace (same rule "
                    "as §6.2 pad_plaintext_json_v2); JSON key order inside the "
                    "encrypted plaintext is not otherwise constrained by §14."
                ),
                "examplePaddedBase64Url": bucket_cases[1]["paddedBase64Url"],
            },
            "envelope": _wire(inputs["envelope"]),
            "aad": inputs["aad"],
            "wire": {
                "fixture": True,
                "referencedWire": inputs["wire"],
                "sha256Base64Url": preview.wire_sha256_base64url(inputs["wire"]),
            },
            "signature": {
                "domain": preview.PREVIEW_SIGNATURE_DOMAIN,
                "preimageBase64Url": _b64u(inputs["preimage"]),
                "senderSigningPublicKey": {
                    "ed25519Base64Url": _b64u(inputs["sender"]["edPublic"]),
                    "mlDsa65Base64Url": _b64u(inputs["sender"]["mlPublic"]),
                },
                "senderSignature": inputs["signature"],
            },
            "wrap": {
                "saltBase64Url": _b64u(inputs["salt"]),
                "wrapKeyHex": _hex(inputs["wrapKey"]),
                "x25519SharedBase64Url": _b64u(inputs["x25519Shared"]),
                "mlKemSharedBase64Url": _b64u(inputs["mlKemShared"]),
                "ikmOrder": "ss_x25519 ‖ ss_mlkem",
                "aeadAad": "not pinned: §14 does not state the AEAD AAD separately from the HKDF info",
            },
            "negatives": [
                {
                    "label": "more than 120 code points",
                    "preview": "a" * 121,
                    "kind": "text",
                    "expected": "malformed_plaintext",
                },
                {
                    "label": "unknown kind",
                    "preview": "ok",
                    "kind": "sticker",
                    "expected": "malformed_plaintext",
                },
                {
                    "label": "non-zero pad",
                    "paddedBase64Url": _b64u(
                        preview.preview_padding("hello preview", "text")["padded"]
                        .replace('"pad":"0', '"pad":"1', 1)
                        .encode("utf-8")
                    ),
                    "expected": "malformed_plaintext",
                },
                {
                    "label": "wire digest uses a non-fscp2 wire",
                    "referencedWire": "fscp1:legacy",
                    "expected": "malformed_plaintext",
                },
            ],
        },
    )


def generate_d2d() -> None:
    inputs = self_test.d2d_inputs()
    plaintext_canonical = canonical.canonical_json(inputs["plaintext"])
    _write(
        "d2d_v2.json",
        {
            "vector": "fscp_v2_d2d_recovery",
            "spec": "documents/security/fscp_v2.md §8, §10.4, §17",
            "provenance": _provenance(),
            "envelope": _wire(inputs["envelope"]),
            "notes": {
                "preimageFixture": (
                    "ciphertextBase64Url in this envelope is a fixed placeholder: §10.4 "
                    "does not state the AEAD AAD separately from the HKDF info, so the "
                    "ciphertext and the signature over it are not pinned as wire bytes; "
                    "the preimage pins the domain, canonicalization and field set."
                ),
            },
            "aad": inputs["aad"],
            "signature": {
                "domain": d2d.D2D_SIGNATURE_DOMAIN,
                "preimageBase64Url": _b64u(inputs["preimage"]),
                "sourceSigningPublicKey": {
                    "ed25519Base64Url": _b64u(inputs["source"]["edPublic"]),
                    "mlDsa65Base64Url": _b64u(inputs["source"]["mlPublic"]),
                },
                "sourceDeviceSignature": inputs["signature"],
            },
            "target": {
                "identityDhPublicKeyBase64Url": _b64u(inputs["targetDhPublic"]),
                "signedPreKeyMlKemPublicKeyBase64Url": _b64u(
                    inputs["targetMlKemPublic"]
                ),
            },
            "wrap": {
                "saltBase64Url": inputs["envelope"]["saltBase64Url"],
                "wrapKeyHex": _hex(inputs["wrapKey"]),
                "x25519SharedBase64Url": _b64u(inputs["x25519Shared"]),
                "mlKemSharedBase64Url": _b64u(inputs["mlKemShared"]),
                "ikmOrder": "ss_x25519 ‖ ss_mlkem",
                "aeadAad": "not pinned: §10.4 does not state the AEAD AAD separately from the HKDF info",
            },
            "plaintext": {
                "object": _wire(inputs["plaintext"]),
                "canonicalBase64Url": _b64u(plaintext_canonical),
                "canonicalSha256Hex": primitives.sha256(plaintext_canonical).hex(),
            },
            "limits": {
                "maxEnvelopeBytes": d2d.MAX_D2D_ENVELOPE_BYTES,
                "maxEpochPlaintextBytes": d2d.MAX_D2D_EPOCH_PLAINTEXT_BYTES,
                "maxTransferredEpochs": d2d.MAX_TRANSFERRED_EPOCHS,
                "maxStagedPlaintextBytes": d2d.MAX_STAGED_PLAINTEXT_BYTES,
                "singleEnvelope": {
                    "subsetCount": 1,
                    "subsetIndex": 0,
                    "subsetKeyEpochIdsEqualsTransferred": True,
                },
            },
            "negatives": [
                {"label": "subsetCount 2", "expected": "recover_key_envelope_invalid"},
                {"label": "subsetIndex >= subsetCount", "expected": "recover_key_envelope_invalid"},
                {"label": "subset differs from transferred", "expected": "recover_key_envelope_invalid"},
                {"label": "empty epoch list", "expected": "recover_key_envelope_invalid"},
                {"label": "unsorted epoch list", "expected": "recover_key_envelope_invalid"},
                {"label": "duplicate epoch id", "expected": "recover_key_envelope_invalid"},
                {"label": "more than 64 epochs", "expected": "recover_key_envelope_invalid"},
                {"label": "plaintext epoch set mismatch", "expected": "envelope_rejected"},
                {"label": "epoch plaintext over 2 MiB", "expected": "recover_key_envelope_too_large"},
                {"label": "envelope over 4 MiB", "expected": "recover_key_envelope_too_large"},
            ],
        },
    )


def generate_normal_epoch_rotation() -> None:
    scenario = self_test.rotation_scenario()
    request = scenario["request"]
    record = scenario["backupRecord"]
    bundle = scenario["publishableBundle"]
    state_machine = [
        {
            "accountState": "locked",
            "hasV2Primary": True,
            "expected": "create one new primary epoch",
            "http": 204,
            "code": None,
        },
        {
            "accountState": "locked",
            "hasV2Primary": True,
            "repeat": "same idempotencyKey + identical body",
            "expected": "idempotent replay, stored result",
            "http": 204,
            "code": None,
        },
        {
            "accountState": "locked",
            "hasV2Primary": True,
            "repeat": "different body or idempotencyKey",
            "expected": "refused",
            "http": 409,
            "code": "messaging.e2e.epochs.not_allowed_in_current_account_state",
        },
        {
            "accountState": "active_new_epoch",
            "hasV2Primary": True,
            "expected": "refused (one epoch per lock transition)",
            "http": 409,
            "code": "messaging.e2e.epochs.not_allowed_in_current_account_state",
        },
        {
            "accountState": "active",
            "hasV2Primary": True,
            "expected": "refused",
            "http": 409,
            "code": "messaging.e2e.epochs.not_allowed_in_current_account_state",
        },
        {
            "accountState": "recovering",
            "hasV2Primary": True,
            "expected": "refused",
            "http": 409,
            "code": "messaging.e2e.epochs.not_allowed_in_current_account_state",
        },
        {
            "accountState": "frozen",
            "hasV2Primary": True,
            "expected": "refused",
            "http": 409,
            "code": "messaging.e2e.epochs.not_allowed_in_current_account_state",
        },
        {
            "accountState": "locked",
            "hasV2Primary": True,
            "request": "accountRecoverySessionId missing/nil",
            "expected": "refused before any write",
            "http": 400,
            "code": None,
        },
    ]
    _write(
        "normal_epoch_rotation_v2.json",
        {
            "vector": "fscp_v2_normal_epoch_rotation",
            "spec": "documents/security/fscp_v2.md §3.7, §10.1, §10.3, §16, §17; D18/D21/D29/D41/D46",
            "provenance": _provenance(),
            "inputs": {
                "userUuid": self_test.USER_UUID,
                "previousPrimaryKeyEpochId": self_test.EPOCH_A,
                "newKeyEpochId": self_test.ROTATED_EPOCH,
                "newDeviceUuid": self_test.ROTATION_DEVICE_UUID,
                "newDeviceKeyId": scenario["deviceKeyId"],
                "newSignedPreKeyId": self_test.ROTATION_SIGNED_PRE_KEY_ID,
                "newOneTimePreKeyId": self_test.ROTATION_ONE_TIME_PRE_KEY_ID,
                "backupKeyId": self_test.ROTATION_BACKUP_KEY_ID,
                "backupPassphrase": self_test.BACKUP_PASSPHRASE,
                "idempotencyKey": self_test.ROTATION_IDEMPOTENCY_KEY,
                "uxConfirmationId": self_test.ROTATION_UX_CONFIRMATION_ID,
                "accountRecoverySessionId": self_test.ROTATION_RECOVERY_SESSION_ID,
                "issuedAt": self_test.ISSUED_AT,
            },
            "newEpochIdentity": {
                "accountIdentityEd25519PublicKeyBase64Url": _b64u(
                    scenario["identity"]["edPublic"]
                ),
                "accountIdentityMlDsa65PublicKeyBase64Url": _b64u(
                    scenario["identity"]["mlPublic"]
                ),
            },
            "bundleSeeds": scenario["seeds"],
            "newDeviceKeyBundle": bundle,
            "bundlePreimages": {
                "unsignedBundleCanonicalBase64Url": _b64u(
                    scenario["unsignedBundleCanonical"]
                ),
                "deviceSignaturePreimageBase64Url": _b64u(
                    scenario["devicePreimage"]
                ),
                "accountBindingPreimageBase64Url": _b64u(
                    scenario["accountPreimage"]
                ),
            },
            "keyBackup": {
                "record": record,
                "aad": backup.backup_aad(record),
                "plaintext": scenario["plaintext"],
                "plaintextCanonicalBase64Url": _b64u(
                    scenario["plaintextCanonical"]
                ),
                "plaintextCanonicalSha256Hex": primitives.sha256(
                    scenario["plaintextCanonical"]
                ).hex(),
                "epochSetCommitment": scenario["epochSetCommitment"],
                "epochSetHashBase64Url": record["epochSetHashBase64Url"],
                "epochSetManifest": scenario["epochSetManifest"],
                "epochSetManifestCanonicalBase64Url": _b64u(
                    canonical.canonical_json(scenario["epochSetManifest"])
                ),
                "outerCanonicalBytes": len(canonical.canonical_json(record)),
            },
            "request": {
                "object": request,
                "canonicalBase64Url": _b64u(
                    canonical.canonical_json(request)
                ),
                "fieldSet": sorted(request.keys()),
            },
            "effects": {
                "previousEpochStatus": "locked",
                "previousEpochIsPrimary": False,
                "previousDevices": "revoked",
                "newEpochStatus": "active",
                "newEpochIsPrimary": True,
                "newDeviceStatus": "active",
                "newDeviceIsGenesis": True,
                "newDeviceBundleRevision": 1,
                "backupRevision": 1,
                "epochSetRevision": 1,
                "watermark": {"lastBackupRevision": 1, "lastRecoveryRevision": 0},
                "accountStateTransition": "locked -> active_new_epoch",
                "previousBackup": "opaque, not rewritten",
                "previousHistory": "unreadable (new backup carries only the new epoch)",
            },
            "stateMachine": state_machine,
            "negatives": [
                {
                    "label": "newKeyEpochId swapped in the request only",
                    "expected": "newDeviceKeyBundle.keyEpochId != newKeyEpochId",
                },
                {
                    "label": "pre-rotation backup reused",
                    "expected": "messaging.e2e.key_backup.epoch_mismatch",
                },
                {
                    "label": "backupRevision 2 on a new epoch",
                    "expected": "messaging.e2e.key_backup.revision_conflict",
                },
                {
                    "label": "epochSetRevision 0",
                    "expected": "messaging.e2e.key_backup.revision_conflict",
                },
                {
                    "label": "request carries stepUpToken",
                    "expected": "field not in the v2 DTO (D46)",
                },
                {
                    "label": "request carries v1 identity fields",
                    "expected": "field not in the v2 DTO",
                },
            ],
        },
    )


def generate_organizer() -> None:
    scenario = self_test.organizer_scenario()
    envelope_object = scenario["envelope"]
    by_device = {
        entry["deviceUuid"]: entry for entry in scenario["recipients"]
    }
    device_rows = []
    for device in scenario["devices"]:
        entry = by_device[device["deviceUuid"]]
        device_rows.append(
            {
                "label": device["label"],
                "deviceUuid": device["deviceUuid"],
                "deviceKeyId": device["deviceKeyId"],
                "signedPreKeyDhPublicKeyBase64Url": device["bundle"][
                    "signedPreKeyDhPublicKeyBase64Url"
                ],
                "signedPreKeyMlKemPublicKeyBase64Url": device["bundle"][
                    "signedPreKeyMlKemPublicKeyBase64Url"
                ],
                "recipient": {
                    key: entry[key] for key in organizer.RECIPIENT_KEYS
                },
                "keyAad": entry["wrap"]["keyAad"],
                "wrapInputs": {
                    "saltBase64Url": entry["saltBase64Url"],
                    "x25519SharedBase64Url": entry["wrap"][
                        "x25519SharedBase64Url"
                    ],
                    "mlKemSharedBase64Url": entry["wrap"][
                        "mlKemSharedBase64Url"
                    ],
                    "wrapKeyHex": entry["wrap"]["wrapKeyHex"],
                    "ikmOrder": "ss_x25519 \u2016 ss_mlkem",
                },
            }
        )
    signer = scenario["signer"]
    owner_bundles = [
        {
            "deviceUuid": device["deviceUuid"],
            "bundle": device["bundle"],
        }
        for device in (signer, scenario["devices"][1])
    ]
    _write(
        "organizer_v2.json",
        {
            "vector": "fscp_v2_organizer",
            "vectors": [
                "fscp_v2_organizer",
                "fscp_v2_organizer_server",
                "fscp_v2_organizer_client_verify",
            ],
            "spec": "documents/security/fscp_v2.md \u00a78, \u00a713, \u00a717",
            "provenance": _provenance(),
            "constants": {
                "wirePrefix": organizer.WIRE_PREFIX,
                "cryptoSuite": organizer.CRYPTO_SUITE,
                "aeadName": organizer.AEAD_NAME,
                "stateAadDomain": organizer.STATE_AAD_DOMAIN,
                "keyAadDomain": organizer.KEY_AAD_DOMAIN,
                "signatureDomain": organizer.SIGNATURE_DOMAIN,
                "stateKeyBytes": organizer.STATE_KEY_BYTES,
                "ephemeralPublicKeyBytes": organizer.EPHEMERAL_PUBLIC_KEY_BYTES,
                "kemCiphertextBytes": organizer.KEM_CIPHERTEXT_BYTES,
                "saltBytes": organizer.SALT_BYTES,
                "aeadNonceBytes": organizer.AEAD_NONCE_BYTES,
                "wrappedStateKeyBytes": organizer.WRAPPED_STATE_KEY_BYTES,
                "maxRecipients": organizer.MAX_RECIPIENTS,
                "maxWireChars": organizer.MAX_WIRE_CHARS,
                "maxInnerBytes": organizer.MAX_INNER_BYTES,
                "minBodyCipherBytes": organizer.MIN_BODY_CIPHER_BYTES,
                "maxBodyCipherBytes": organizer.MAX_BODY_CIPHER_BYTES,
                "maxStateEntities": organizer.MAX_STATE_ENTITIES,
            },
            "inputs": {
                "ownerUserUuid": scenario["owner"],
                "keyEpochId": scenario["keyEpochId"],
                "revision": scenario["revision"],
                "updatedAt": scenario["updatedAt"],
                "signingDeviceUuid": signer["deviceUuid"],
                "stateKeyHex": scenario["stateKey"].hex(),
            },
            "epochAccountIdentity": {
                "ed25519PublicKeyBase64Url": _b64u(
                    scenario["identity"]["edPublic"]
                ),
                "mlDsa65PublicKeyBase64Url": _b64u(
                    scenario["identity"]["mlPublic"]
                ),
            },
            "ownerBundles": owner_bundles,
            "registry": scenario["registry"],
            "state": {
                "plaintext": scenario["state"],
                "canonicalBase64Url": _b64u(scenario["stateCanonical"]),
                "padding": envelope.padding_details(
                    scenario["stateCanonical"].decode("utf-8")
                ),
                "paddedBase64Url": _b64u(scenario["statePadded"].encode("utf-8")),
            },
            "body": {
                "aad": scenario["bodyAad"],
                "nonceBase64Url": _b64u(scenario["bodyNonce"]),
                "ciphertextBase64Url": _b64u(scenario["bodyCiphertext"]),
                "ciphertextBytes": len(scenario["bodyCiphertext"]),
            },
            "devices": device_rows,
            "envelope": envelope_object,
            "unsignedCanonicalBase64Url": _b64u(
                organizer.canonical_without_signature(envelope_object)
            ),
            "signature": {
                "domain": organizer.SIGNATURE_DOMAIN,
                "preimageBase64Url": _b64u(
                    organizer.signature_preimage(envelope_object)
                ),
                "senderSigningPublicKey": envelope_object["senderSigningPublicKey"],
                "senderSignature": envelope_object["senderSignature"],
            },
            "wire": scenario["wire"],
            "serverCases": scenario["serverCases"],
            "clientCases": scenario["clientCases"],
            "negatives": scenario["negatives"],
            "notes": {
                "serverRules": (
                    "\u00a713: prefix/base64url/JSON, version 2, cryptoSuite FCS-2, owner == "
                    "authenticated user, keyEpochId == current primary epoch, revision == "
                    "stored + 1 (409), recipients == active owner devices in canonical "
                    "(deviceUuid, recipientDeviceKeyId) lowercase order, recipientDeviceKeyId "
                    "derived from device/epoch, key lengths, senderSigningPublicKey == "
                    "registry, hybrid signature, \u2264 16 recipients. Payload is never decrypted."
                ),
                "clientRules": (
                    "\u00a713: both senderSignature halves against the account-bound owner "
                    "bundle, body/key AAD, recipientDeviceKeyId, revision and recipients[] "
                    "before applying any state; failure keeps the local state."
                ),
                "recipientOrder": (
                    "recipients[] is sorted by (deviceUuid, recipientDeviceKeyId) in "
                    "lowercase UUID string order before signing; an unsorted array is rejected."
                ),
                "specVectorNames": (
                    "fscp_v2_organizer \u2014 wire/AAD/preimage; fscp_v2_organizer_server \u2014 "
                    "serverCases; fscp_v2_organizer_client_verify \u2014 clientCases; the "
                    "`tampered ed25519 signature half` negative is the \u00a717 "
                    "`organizer_client_signature_invalid` case."
                ),
                "keyWrap": (
                    "wrapKey = HKDF-SHA-256(salt 32 B, ss_x25519 \u2016 ss_mlkem, "
                    "info=key AAD, L=32); the state key is wrapped with XChaCha20-Poly1305 "
                    "using the same key AAD line."
                ),
            },
        },
    )


def generate_wire_validator() -> None:
    _write("wire_validator_v2.json", wire_validator.build_vector())


def main() -> None:
    self_test.main()
    generate_ids()
    generate_pqxdh()
    generate_device_bundle()
    generate_ratchet()
    generate_canonical()
    generate_envelope()
    generate_safety_number()
    generate_backup()
    generate_normal_epoch_rotation()
    generate_media()
    generate_preview()
    generate_d2d()
    generate_organizer()
    generate_wire_validator()


if __name__ == "__main__":
    try:
        main()
    except Exception as error:  # noqa: BLE001 - golden generation must fail loudly
        print(json.dumps({"status": "fail", "error": str(error)}, ensure_ascii=False))
        raise SystemExit(1) from error
