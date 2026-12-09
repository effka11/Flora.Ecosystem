# FCS-2 independent Python harness (`tools/fscp_harness`)

Test-only reference implementation for FCS-2 (phase `FCS2-2`). It exists to:

- pin and reproduce the FIPS 203/204 primitives with an implementation independent of Rust;
- generate byte goldens **before** the Rust `fscp_core` / `fscp_crypto` / `fscp_client` implementation;
- provide a differential oracle for the Rust implementation and the Vectors lane.

This directory is not production code. It must never be linked into clients, servers, backup/recovery,
or messaging paths. Fixed seeds in goldens are test vectors, not secrets.

## Provenance

| Component | Version | License | Source |
| --- | --- | --- | --- |
| ML-KEM-768 | `kyber-py` 1.2.0 | MIT OR Apache-2.0 | [`GiacomoPope/kyber-py`](https://github.com/GiacomoPope/kyber-py), commit `897923667b2fa80afcf910fc8c1825dddf54a97d` |
| ML-DSA-65 | `dilithium-py` 1.5.1 | MIT | [`GiacomoPope/dilithium-py`](https://github.com/GiacomoPope/dilithium-py), commit `23cb5ee9dd7fa15d9e3c17527e7964c58f3cc549` |
| X25519/Ed25519/HKDF/Argon2id | `cryptography` 48.0.0 | Apache-2.0 OR BSD-3-Clause | PyCA |
| XChaCha20-Poly1305 / secretstream | `PyNaCl` 1.6.2 | Apache-2.0 | libsodium (cross-check oracle) |

The PQ implementations are pure Python. The harness imports no Rust code and no production FCS-2
module. `self_test.py` rejects `ctypes`/`cffi`/`subprocess` imports in harness modules. The deterministic
secretstream reference (`secretstream.py`) is pure Python and is cross-checked against libsodium in both
directions by `self_test.py`.

Machine-readable provenance, wheel hashes and NIST ACVP source hashes: [`provenance.json`](provenance.json).
Pinned Python dependencies: [`requirements.txt`](requirements.txt).

## KAT

`kat/ml_kem_768.json` and `kat/ml_dsa_65.json` are minimal extracts from the NIST ACVP-Server
sample vectors (FIPS 203 / FIPS 204). The full source URLs and SHA-256 hashes are recorded in the files
and in `provenance.json`; `kat.py` re-fetches and re-pins them.

The ACVP `ML-DSA-sigVer` sample contains invalid-signature cases only; valid verification is covered by
the `sigGen` KAT in `self_test.py`.

## Commands

```sh
python tools/fscp_harness/self_test.py
python tools/fscp_harness/generate_goldens.py
python tools/fscp_harness/kat.py        # only when re-pinning NIST vectors
```

`generate_goldens.py` runs the self-test first and refuses to write goldens if any check fails.

## Goldens

| File | Covers |
| --- | --- |
| `goldens/ids_v2.json` | `deviceKeyId` UUIDv5, DM `conversationUuid` UUIDv5, `sessionId` from a fixed transcript |
| `goldens/pqxdh_v2.json` | full PQXDH with OPK and without OPK: DH1–DH4, `ss_x25519`, `ss_mlkem`, transcript, `sessionId`, root key, both sides |
| `goldens/device_bundle_v2.json` | signed active `UserDeviceKey` v2: published bundle (OPK pool, `previewKey: null`) and envelope copy (empty pool); canonical preimage and SHA-256 |
| `goldens/ratchet_v2.json` | `KDF_RK`, `KDF_CK`, three message keys, rekey |
| `goldens/canonical_v2.json` | canonical JSON: UTF-16 key order, escaping, arrays, integers |
| `goldens/envelope_v2.json` | full DM envelope v2: §6.2 padding (+ boundary/negative cases), §6.3 body/recipient AAD, body and recipient wraps, §6.4 canonical envelope and hybrid signature, `fscp2:` wire, §7.8/§7.8a recipient-policy cases, §10.1 ratchet-state shape, §6.2 plaintext negatives |
| `goldens/safety_number_v2.json` | §9 safety number: preimage, SHA-512 hex, order independence, wrong-epoch and swapped-key negatives |
| `goldens/backup_v2.json` | §10.1/§10.2 backup and recovery: KDF input bytes, Argon2id keys, AAD with `kdf.*`/`aead.name` and `wordlist.*`, canonical plaintext, `epochSetHash` commitment, `unlock-complete.v2` payload/hashes/both-half signatures, D62 limits |
| `goldens/normal_epoch_rotation_v2.json` | §3.7 normal v2 epoch rotation (D41): the new active genesis `UserDeviceKey` v2 (both signatures, deterministic ML-DSA-65) rebuilt from pinned seeds, the single-epoch backup plaintext/`epochSetHash`/record at revision 1, the D45 `epochSetManifest`, the exact `POST .../epochs` body (no `stepUpToken`, no v1 fields), the expected server effects and the FSM/refusal table |
| `goldens/media_v2.json` | §11 media STREAM: chunkSize 65536, stream-length formula and boundary sizes, per-kind caps/max sizes, byte-exact tiny stream, multi-chunk digests, encryption block, negatives |
| `goldens/preview_v2.json` | §14 preview: pad buckets 128/256/512/768, padded text, AAD, referenced-wire digest, signature preimage, HKDF wrap key |
| `goldens/organizer_v2.json` | §13 organizer v2: canonical unsigned envelope, body/key AAD lines, hybrid-signature preimage, `fscporg2:` wire, per-device wrap inputs, registry snapshot, owner bundles, server/client case tables, negatives (unsorted recipients, duplicate device, wrong lengths, wrong owner, revision 0, 17 recipients, bad signature) |
| `goldens/d2d_v2.json` | §10.4 D2D recovery: AAD, source signature preimage, epoch material/plaintext epoch-set check, HKDF wrap key, envelope/epoch caps, single-envelope negatives |
| `goldens/wire_validator_v2.json` | §7 server sequence: 56 cases (`fscp_v2_wire_validator_v1`), fixtures F0–F18, expected `{httpStatus, code}` from §16, §8 canonical/limit negatives and §7.7 replay-before-registry |

`documents/test-vectors/**` remains regenerate-only and is not edited by this harness. These goldens are
harness-owned pre-implementation artifacts for the Vectors lane; promotion goes through the owning
regeneration path.

## Covered by `self_test.py`

- FIPS 203 ML-KEM-768 keyGen / Encaps / Decaps KAT, plus implicit rejection on a tampered ciphertext.
- FIPS 204 ML-DSA-65 keyGen / deterministic sigGen / verify KAT, plus hedged signing with fixed `rnd`
  and an invalid ACVP signature.
- RFC 7748 X25519 (Alice/Bob/shared secret and all-zero rejection), RFC 8032 Ed25519,
  RFC 5869 HKDF-SHA-256, SHA-256/SHA-512, RFC 9106 Argon2id, XChaCha20-Poly1305 regression vector.
- FCS-2 canonical JSON, identifiers, PQXDH (with/without OPK), device-bundle signatures,
  Double Ratchet KDF, DM envelope v2 (§6.2 padding/plaintext rules, §6.3 AAD, body and
  recipient AEAD, §6.4 hybrid signature, `fscp2:` wire, §7.8/§7.8a recipient policy),
  safety number v2 (§9), backup/recovery/unlock v2 (§10.1–§10.3), normal epoch rotation (§3.7),
  media STREAM framing and
  secretstream chunk AEAD (§11, cross-checked with libsodium), preview pad/AAD/preimage
  and wrap key (§14), organizer wire/AAD/preimage/wrap key and its negatives (§13),
  D2D AAD/preimage/epoch-set/wrap key (§10.4), the §7 wire-validator case table
  (`fscp_v2_wire_validator_v1`: unique `caseId`, 56 cases, §16 codes and statuses,
  fixture model, two byte-identical builds), and pinned library versions.

## Not yet covered (later FCS2 harness slices)

- Franking and groups (`4c-franking` is post-G2, D68; groups are v2.1, D17).
- Persisted replay store and key-backup merge/prune policies (`FCS2-3b-1`/`3b-2`).

The §7 server sequence itself is covered by `wire_validator.py` (case table and §16 codes); its
Rust consumer, not the harness, proves that the production validator returns those codes.
