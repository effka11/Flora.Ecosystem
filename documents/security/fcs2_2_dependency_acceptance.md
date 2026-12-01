# FCS2-2 dependency acceptance record

Status: accepted for the FCS-2 crypto core (2026-12-01). Owner: FCS-2 program owner (product
owner role, D47); security sign-off remains `FCS2-G1`.

Scope: the crates that implement `documents/security/fscp_v2.md` behind the build-time feature
`fcs2` — `fscp-crypto`, `fscp-core`, `fscp-client`. Versions are pinned by `Cargo.lock`; the
workspace manifests keep `default-features = false` and `features = ["alloc"]` for the two
post-quantum crates.

## Accepted dependencies

| Crate | Version | License | Role in FCS-2 | Audit / constant-time note |
|---|---|---|---|---|
| `ml-kem` | 0.3.2 | Apache-2.0 OR MIT | FIPS 203 ML-KEM-768 encapsulation/decapsulation (`fscp_crypto::v2::ml_kem`) | RustCrypto implementation; the `hazmat` feature is **not enabled in any profile**; encapsulation randomness is caller-supplied (`m` or `SecureRandom`), decapsulation keeps FIPS 203 implicit rejection. |
| `ml-dsa` | 0.1.2 | Apache-2.0 OR MIT | FIPS 204 ML-DSA-65 verification (the single hybrid verifier in `fscp_core::v2::hybrid_signature`); signing is test-only (`fscp-client` dev-dependency) | RustCrypto implementation; production uses verification only. FIPS 204 ACVP keyGen and sigVer KATs are consumed by `fscp_core::v2::kat_tests`; valid signatures arrive through the differential `device_bundle_v2` goldens. |
| `x25519-dalek` | 2.0.1 | BSD-3-Clause | X25519 for PQXDH and the ratchet DH | Constant-time scalar multiplication; the RFC 7748 all-zero check is implemented in `fscp_crypto::v2::x25519`. |
| `ed25519-dalek` | 2.2.0 | BSD-3-Clause | Ed25519 half of the hybrid signature and device keys | Constant-time verification path used by `verify_hybrid_signature_v2`. |
| `curve25519-dalek` | 4.1.3 | BSD-3-Clause | Transitive backend of the two dalek crates | See the open advisory below. |
| `chacha20poly1305` | 0.10.1 | Apache-2.0 OR MIT | XChaCha20-Poly1305 body/backup/media AEAD | RustCrypto AEAD; nonces are 24-byte random or derived, never reused by the envelope builders. |
| `hkdf` | 0.12.4 | Apache-2.0 OR MIT | HKDF-SHA-256 for `KDF_RK` / `KDF_CK` and wrap keys | RFC 5869; outputs are zeroized by the callers. |
| `sha2` | 0.10.9 | Apache-2.0 OR MIT | SHA-256 transcript, ids, safety number | RustCrypto; no secret-dependent branches in the FCS-2 code. |
| `argon2` | 0.5.3 | Apache-2.0 OR MIT | Argon2id for backup/recovery KDF | Parameters are validated against the §10 minima; the passphrase is never normalized for backups. |
| `subtle` | 2.6.1 | BSD-3-Clause | Constant-time comparisons (MAC/tag/secret equality) | Used instead of `==` for secret material. |
| `zeroize` | 1.9.0 | Apache-2.0 OR MIT | Wiping shared secrets, seeds and expanded keys | Applied to `PqxdhClassicalSecret`, `HybridSharedSecret` and state buffers. |
| `unicode-normalization` | 0.1.25 | Apache-2.0 OR MIT | NFC normalization of the recovery phrase | Only the recovery phrase is normalized; the backup passphrase is not. |
| `base64` | 0.22.1 | Apache-2.0 OR MIT | Strict unpadded base64url on the v2 wire | Padding and non-canonical alphabets are rejected. |
| `uuid` | 1.23.5 | Apache-2.0 OR MIT | UUIDv5 id derivation and strict UUID parsing | v5 is deterministic; the crate's `v7` feature is enabled workspace-wide, so `wasm32-unknown-unknown` needs a randomness backend. The three FCS-2 crates enable `uuid`'s `js` feature only under `cfg(target_arch = "wasm32")`; no FCS-2 path draws randomness from `uuid`. |

## Wasm and randomness

- `cargo build -p fscp-crypto -p fscp-core -p fscp-client --target wasm32-unknown-unknown --features fcs2` is green (the wasm-only `uuid` `js` backend fixes the crate's compile gate).
- `cargo check -p fscp-crypto -p fscp-core -p fscp-client --no-default-features --target wasm32-unknown-unknown` is green.
- Production randomness comes from the injected `SecureRandom` port (`fscp_crypto::random`); FCS-2 code does not call ambient `getrandom`. The `uuid` `js` feature is required by the crate's own compile gate and is not used as a crypto RNG.

## Retirements

- `fscp-hybrid-kem-v2draft-v1` has no references in `products/`, `tools/` or the workspace manifests (vector, test and parity consumer removed).
- `ml-kem`'s `hazmat` feature is not enabled: `cargo tree -e features` shows no `hazmat` node in the `fcs2` or default profiles.

## Open advisory

`cargo deny check` fails on **RUSTSEC-2026-0620** (`curve25519-dalek` 4.1.3): the AVX-512 backend
can produce incorrect scalar-multiplication outputs on attacker-chosen Edwards/Ristretto points.
The advisory affects only builds that enable the AVX-512 backend; this workspace does not enable
it, and the fix (`curve25519-dalek` >= 5.1.0 with `ed25519-dalek`/`x25519-dalek` 3.0) is tracked as
a separate security wave because it requires re-running the FIPS 203/204 KATs and the byte
goldens. The gate is not waived.

## Verification evidence

- `cargo test -p fscp-crypto -p fscp-core -p fscp-client --features fcs2`: 655 passed.
- `cargo test --workspace --features fcs2`: 3508 passed, 0 failed, 7 ignored.
- `cargo test --workspace`: 3048 passed, 0 failed, 7 ignored.
- `cargo clippy -p fscp-crypto -p fscp-core -p fscp-client --all-targets --features fcs2 -- -D warnings` and the default profile: green.
- `cargo fmt --all --check`; `pwsh ./tools/validate_architecture_rust.ps1` (79 crates); `node tools/check_fscp_purity.mjs` (128 files, 0 violations).
- `python tools/fscp_harness/self_test.py`: 292 checks ok (FIPS 203/204 KAT, RFC vectors, PQXDH, ratchet, envelope, backup, media, preview, D2D, organizer).
- `cargo deny check`: licenses/bans/sources ok; advisories fail on RUSTSEC-2026-0620 as recorded above.
