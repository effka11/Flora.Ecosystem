//! FSCP performance harness (P2 exit measurements).
//!
//! Contract: `documents/plan/fscp-perf-protocol.md` — scenarios (its §2), fixtures,
//! protocol (warmup 5 / measure 30, p50/p95/p99, §3). Plain `std::time::Instant`;
//! no `criterion` (not in the workspace). Deterministic fixtures (`sequence_random`
//! byte counter, fixed keys/messages) — no random sizes between runs, no
//! wall-clock-dependent logic inside the measured code.
//!
//! # One process per scenario (§3)
//!
//! The protocol asks for "один процесс на сценарий". Pass a scenario name to select
//! one (substring match) — e.g. `cargo bench -p flora-client-fscp --bench fscp_perf
//! -- ratchet.step`. With no argument every scenario runs in this one process, which
//! is convenient for the CI gate but co-locates sustained memory-bound work; the
//! Argon2id scenarios are then noticeably slower (see the report's thermal note).
//!
//! # Two protocol facts the harness makes explicit rather than hiding
//!
//! * **No Double Ratchet in FSCP v1** (`documents/known/security.md`
//!   `fscp-no-ratchet`). The measured "ratchet step" is therefore the per-message
//!   key-derivation step the v1 RKE wire actually performs — one X25519 scalarmult
//!   plus one HKDF-SHA-256 expand — chained over a fixed 1000-step transcript
//!   through the kernel's public API. It is not a symmetric/DH-ratchet state
//!   machine, because v1 has none.
//! * **The organizer entity cap is `FSCP_ORGANIZER_MAX_ENTITIES` (64)**, not the 256
//!   the protocol text names; the kernel's builder rejects (and the normaliser
//!   truncates) anything larger. The fixture is the maximum the kernel accepts.
//!
//! Every scenario reports the whole-iteration latency and, where an iteration runs
//! many sub-operations (1000 crypto ops, 1000 ratchet steps), the aggregated
//! per-operation latency as well.

use std::time::Instant;

use fscp_client::{
    BuildDeviceRecoveryEnvelopeParams, BuildFscpGroupWireEnvelopeParams,
    BuildFscpOrganizerWireEnvelopeParams, ConversationKeyBackup, CreateKeyBackupParams,
    DecryptFscpGroupWireEnvelopeParams, DecryptFscpOrganizerWireEnvelopeParams,
    DeviceRecoveryExpectations, FSCP_ORGANIZER_MAX_ENTITIES, FscpDeviceRecoveryEpoch,
    FscpDeviceRecoveryPayload, FscpGroupRecipientInput, FscpOrganizerNormalizeFallback,
    FscpWireClock, KEY_BACKUP_KDF_ITERATIONS, KEY_BACKUP_KDF_MEMORY_KIB, KeyBackupPlaintext,
    KeyEpochBackupEntry, KeyEpochStatus, OpenDeviceRecoveryEnvelopeParams,
    build_device_recovery_envelope, build_fscp_group_wire_envelope,
    build_fscp_organizer_wire_envelope, create_key_backup, decrypt_fscp_group_wire_envelope,
    decrypt_fscp_organizer_wire_envelope, decrypt_key_backup, open_device_recovery_envelope,
};
use fscp_crypto::aead::{AeadKey, AeadNonce, decrypt as aead_open, encrypt as aead_seal};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{Ed25519Keypair, verify_detached};
use fscp_crypto::pwhash::{PWHASH_ALG_ARGON2ID13, crypto_pwhash};
use fscp_crypto::random::{SecureRandom, random_bytes};
use fscp_crypto::rke::{RKE_SALT_BYTES, derive_wrap_key};
use fscp_crypto::x25519::{X25519SecretKey, scalarmult};
use serde_json::{Value, json};
use uuid::Uuid;

// ── Protocol constants (documents/plan/fscp-perf-protocol.md §3) ──────────────

const WARMUP: usize = 5;
const MEASURE: usize = 30;
/// `Crypto ops` fixture: 1000 operations per measured iteration (§2).
const CRYPTO_OPS: usize = 1000;
/// `Ratchet step` fixture: N = 1000 steps per measured iteration (§2).
const RATCHET_STEPS: usize = 1000;
/// `Group fan-out 128`: sender + 127 recipients (§2).
const GROUP_MEMBERS: usize = 128;
/// `Device recovery`: D2D envelope with 64 epochs (the kernel cap, §2).
const DEVICE_RECOVERY_EPOCHS: usize = 64;

const NOW_MS: i64 = 1_754_000_000_000;
const UPDATED_AT: &str = "2026-08-02T10:00:00.000Z";
const CREATED_AT: &str = "2026-08-02T00:00:00.000Z";

// ── Fixture helpers ───────────────────────────────────────────────────────────

/// Deterministic host CSPRNG: a plain byte counter (the kernel has no ambient RNG).
fn sequence_random() -> impl FnMut(&mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
    let mut next = 0_u8;
    move |dst: &mut [u8]| {
        for slot in dst {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    }
}

fn rand_bytes<const N: usize>(rng: &mut impl SecureRandom) -> [u8; N] {
    random_bytes::<N, _>(rng).expect("deterministic rng never fails")
}

fn uuid_by_index(index: u128) -> Uuid {
    // Any 128-bit value is a valid UUID; the set is fixed and unique per index.
    Uuid::from_u128(0xD00D_0000_0000_4000_8000_0000_0000_0000_u128 + index)
}

// ── Measurement core ──────────────────────────────────────────────────────────

/// Percentile summary over a sample set. Latencies are nanoseconds internally.
#[derive(Clone, Copy)]
struct Stats {
    count: usize,
    mean: f64,
    min: f64,
    p50: f64,
    p95: f64,
    p99: f64,
    max: f64,
}

/// Nearest-rank percentile (`ceil(p/100 * n)`, clamped) over a sorted copy.
fn percentiles(mut samples: Vec<f64>) -> Stats {
    assert!(!samples.is_empty(), "a scenario must produce samples");
    let count = samples.len();
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pick = |percent: f64| -> f64 {
        let rank = ((percent / 100.0) * count as f64).ceil() as usize;
        samples[rank.saturating_sub(1).min(count - 1)]
    };
    let mean = samples.iter().sum::<f64>() / count as f64;
    Stats {
        count,
        mean,
        min: samples[0],
        p50: pick(50.0),
        p95: pick(95.0),
        p99: pick(99.0),
        max: samples[count - 1],
    }
}

/// One measured scenario: whole-iteration latencies plus, when an iteration runs
/// many sub-operations, the aggregated sub-operation latencies.
struct Scenario {
    iteration: Stats,
    per_op: Option<Stats>,
}

/// Runs `WARMUP` unmeasured iterations, then `MEASURE` measured ones. `body` returns
/// the sub-operation latencies (nanoseconds) it observed while running one iteration;
/// return an empty vector for scenarios without a sub-operation breakdown.
fn run_scenario<F>(mut body: F) -> Scenario
where
    F: FnMut() -> Vec<f64>,
{
    for _ in 0..WARMUP {
        let _ = body();
    }
    let mut iteration_ns = Vec::with_capacity(MEASURE);
    let mut inner_ns = Vec::new();
    for _ in 0..MEASURE {
        let started = Instant::now();
        let inner = body();
        iteration_ns.push(started.elapsed().as_nanos() as f64);
        inner_ns.extend(inner);
    }
    Scenario {
        iteration: percentiles(iteration_ns),
        per_op: if inner_ns.is_empty() {
            None
        } else {
            Some(percentiles(inner_ns))
        },
    }
}

/// Times a single call and returns its latency in nanoseconds.
fn timed<R>(f: impl FnOnce() -> R) -> f64 {
    let started = Instant::now();
    let result = f();
    let elapsed = started.elapsed().as_nanos() as f64;
    drop(result);
    elapsed
}

/// Nanoseconds → milliseconds, rounded to a tenth of a microsecond.
fn ms(nanoseconds: f64) -> f64 {
    (nanoseconds / 1_000_000.0 * 10_000.0).round() / 10_000.0
}

fn stats_json(stats: Stats) -> Value {
    json!({
        "count": stats.count,
        "min_ms": ms(stats.min),
        "p50_ms": ms(stats.p50),
        "p95_ms": ms(stats.p95),
        "p99_ms": ms(stats.p99),
        "max_ms": ms(stats.max),
        "mean_ms": ms(stats.mean),
    })
}

// ── Crypto ops fixtures and scenarios ─────────────────────────────────────────

/// Shared, fixed inputs of the six crypto operations (built once per scenario).
struct CryptoFixture {
    secret: X25519SecretKey,
    peer: fscp_crypto::x25519::X25519PublicKey,
    signing: Ed25519Keypair,
    signing_public: fscp_crypto::ed25519::Ed25519PublicKey,
    message: Vec<u8>,
    signature: fscp_crypto::ed25519::Ed25519Signature,
    aead_key: AeadKey,
    aead_nonce: AeadNonce,
    aad: Vec<u8>,
    plaintext: Vec<u8>,
    ciphertext: Vec<u8>,
    shared: fscp_crypto::x25519::X25519SharedSecret,
    salt: [u8; RKE_SALT_BYTES],
    info: &'static str,
}

fn crypto_fixture() -> CryptoFixture {
    let mut rng = sequence_random();
    let secret = X25519SecretKey::from_bytes(rand_bytes::<32>(&mut rng));
    let peer_secret = X25519SecretKey::from_bytes(rand_bytes::<32>(&mut rng));
    let peer = peer_secret.public_key();

    let signing = Ed25519Keypair::from_seed(&rand_bytes::<32>(&mut rng));
    let signing_public = signing.public_key();
    let message = b"flora.fscp.perf.crypto-op".to_vec();
    let signature = signing.sign_detached(&message);

    let aead_key = AeadKey::from_bytes(rand_bytes::<32>(&mut rng));
    let aead_nonce = AeadNonce::from_bytes(rand_bytes::<24>(&mut rng));
    let aad = b"flora.messaging.message.v1 | perf".to_vec();
    let plaintext = vec![0x42_u8; 256];
    let ciphertext =
        aead_seal(&aead_key, &aead_nonce, Some(&aad), &plaintext).expect("crypto-op fixture seals");
    let shared = scalarmult(&secret, &peer).expect("crypto-op fixture scalarmults");

    CryptoFixture {
        secret,
        peer,
        signing,
        signing_public,
        message,
        signature,
        aead_key,
        aead_nonce,
        aad,
        plaintext,
        ciphertext,
        shared,
        salt: [0x5A_u8; RKE_SALT_BYTES],
        info: "flora.messaging.key-envelope.v1 | perf",
    }
}

fn scenario_crypto_scalarmult() -> Scenario {
    let f = crypto_fixture();
    run_scenario(|| {
        let mut inner = Vec::with_capacity(CRYPTO_OPS);
        for _ in 0..CRYPTO_OPS {
            inner.push(timed(|| {
                scalarmult(&f.secret, &f.peer).expect("scalarmult succeeds")
            }));
        }
        inner
    })
}

fn scenario_crypto_ed25519_sign() -> Scenario {
    let f = crypto_fixture();
    run_scenario(|| {
        let mut inner = Vec::with_capacity(CRYPTO_OPS);
        for _ in 0..CRYPTO_OPS {
            inner.push(timed(|| f.signing.sign_detached(&f.message)));
        }
        inner
    })
}

fn scenario_crypto_ed25519_verify() -> Scenario {
    let f = crypto_fixture();
    run_scenario(|| {
        let mut inner = Vec::with_capacity(CRYPTO_OPS);
        for _ in 0..CRYPTO_OPS {
            inner.push(timed(|| {
                verify_detached(&f.signing_public, &f.message, &f.signature)
                    .expect("signature verifies")
            }));
        }
        inner
    })
}

fn scenario_crypto_seal() -> Scenario {
    let f = crypto_fixture();
    run_scenario(|| {
        let mut inner = Vec::with_capacity(CRYPTO_OPS);
        for _ in 0..CRYPTO_OPS {
            inner.push(timed(|| {
                aead_seal(&f.aead_key, &f.aead_nonce, Some(&f.aad), &f.plaintext)
                    .expect("seal succeeds")
            }));
        }
        inner
    })
}

fn scenario_crypto_open() -> Scenario {
    let f = crypto_fixture();
    run_scenario(|| {
        let mut inner = Vec::with_capacity(CRYPTO_OPS);
        for _ in 0..CRYPTO_OPS {
            inner.push(timed(|| {
                aead_open(&f.aead_key, &f.aead_nonce, Some(&f.aad), &f.ciphertext)
                    .expect("open succeeds")
            }));
        }
        inner
    })
}

fn scenario_crypto_hkdf() -> Scenario {
    let f = crypto_fixture();
    run_scenario(|| {
        let mut inner = Vec::with_capacity(CRYPTO_OPS);
        for _ in 0..CRYPTO_OPS {
            inner.push(timed(|| {
                derive_wrap_key(&f.shared, &f.salt, f.info).expect("hkdf succeeds")
            }));
        }
        inner
    })
}

/// `Ratchet step` (§2): fixed 1000-step transcript, no I/O. See the module note —
/// v1 has no ratchet, so a step is the RKE per-message derivation (scalarmult + HKDF).
fn scenario_ratchet_step() -> Scenario {
    let seed = [0x33_u8; 32];
    let peer = X25519SecretKey::from_bytes([0x44_u8; 32]).public_key();
    let salt = [0x55_u8; RKE_SALT_BYTES];
    let info = "flora.messaging.ratchet-step.v1";

    run_scenario(|| {
        let mut state = X25519SecretKey::from_bytes(seed);
        let mut inner = Vec::with_capacity(RATCHET_STEPS);
        for _ in 0..RATCHET_STEPS {
            let started = Instant::now();
            let shared = scalarmult(&state, &peer).expect("ratchet scalarmult");
            let next = derive_wrap_key(&shared, &salt, info).expect("ratchet hkdf");
            inner.push(started.elapsed().as_nanos() as f64);
            state = X25519SecretKey::from_bytes(*next);
        }
        inner
    })
}

/// `Group fan-out 128` (§2): build an envelope for 128 members (one RKE each) and
/// decrypt the sender self-copy.
fn scenario_group_fan_out() -> Scenario {
    let mut rng = sequence_random();
    let sender_uuid = uuid_by_index(0);
    let sender_viewer = sender_uuid.to_string();
    let sender_agreement = rand_bytes::<32>(&mut rng);
    let sender_seed = rand_bytes::<32>(&mut rng);
    let sender_signing = Ed25519Keypair::from_seed(&sender_seed);
    let mut signing_private = sender_seed.to_vec();
    signing_private.extend_from_slice(sender_signing.public_key().as_bytes());

    let mut recipients: Vec<FscpGroupRecipientInput> = Vec::with_capacity(GROUP_MEMBERS - 1);
    for index in 1..GROUP_MEMBERS as u128 {
        let secret = X25519SecretKey::from_bytes(rand_bytes::<32>(&mut rng));
        recipients.push(FscpGroupRecipientInput {
            user_uuid: uuid_by_index(index),
            agreement_public_key: *secret.public_key().as_bytes(),
        });
    }
    assert_eq!(recipients.len() + 1, GROUP_MEMBERS);

    let clock = FscpWireClock {
        message_uuid: Uuid::from_u128(0x9999_9999_9999_4999_8999_9999_9999_9999),
        message_key_id: Uuid::from_u128(0x8888_8888_8888_4888_8888_8888_8888_8888),
        created_at: CREATED_AT.to_string(),
    };
    let params = BuildFscpGroupWireEnvelopeParams {
        conversation_uuid: Uuid::from_u128(0x1111_1111_2222_4333_8444_5555_5555_5555),
        sender_user_uuid: sender_uuid,
        sender_agreement_private_key: sender_agreement,
        sender_signing_private_key: signing_private,
        recipients,
        message_body: Some(String::from("fscp perf fan-out")),
        message_payload: None,
    };

    run_scenario(|| {
        let mut rng = sequence_random();
        let wire = build_fscp_group_wire_envelope(&mut rng, &clock, &params)
            .expect("group build succeeds");
        decrypt_fscp_group_wire_envelope(&DecryptFscpGroupWireEnvelopeParams {
            wire: &wire,
            viewer_user_uuid: &sender_viewer,
            agreement_private_key: &sender_agreement,
        })
        .expect("sender self-copy decrypts");
        Vec::new()
    })
}

// ── Key backup fixtures and scenarios ─────────────────────────────────────────

const BACKUP_USER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const BACKUP_PASSWORD: &str = "correct horse battery staple";

fn backup_plaintext() -> KeyBackupPlaintext {
    KeyBackupPlaintext {
        primary_key_epoch_id: String::from("11111111-1111-4111-8111-111111111111"),
        key_epochs: vec![KeyEpochBackupEntry {
            key_epoch_id: String::from("11111111-1111-4111-8111-111111111111"),
            status: KeyEpochStatus::Active,
            root_key_base64_url: base64url::encode(&[0x11_u8; 32]),
            epoch_account_identity_private_key_base64_url: base64url::encode(&[0x22_u8; 64]),
            epoch_account_identity_public_key_base64_url: base64url::encode(&[0x33_u8; 32]),
            conversation_key_backups: vec![ConversationKeyBackup {
                conversation_uuid: String::from("22222222-2222-4222-8222-222222222222"),
                conversation_key_base64_url: base64url::encode(&[0x44_u8; 32]),
                ratchet_state_base64_url: base64url::encode(&[0x55_u8; 16]),
            }],
        }],
    }
}

fn backup_create_params(plaintext: &KeyBackupPlaintext) -> CreateKeyBackupParams<'_> {
    CreateKeyBackupParams {
        user_uuid: BACKUP_USER,
        password: BACKUP_PASSWORD,
        plaintext,
        backup_revision: 1,
        epoch_set_revision: 1,
        backup_key_id: "ffffffff-ffff-4fff-8fff-ffffffffffff",
        kdf: None, // SoT production parameters (Argon2id, 64 MiB, 3 passes).
    }
}

/// `Key backup` create (§2): Argon2id + AEAD with the SoT parameters.
fn scenario_key_backup_create() -> Scenario {
    let plaintext = backup_plaintext();
    let params = backup_create_params(&plaintext);
    run_scenario(|| {
        let mut rng = sequence_random();
        create_key_backup(&mut rng, &params).expect("key backup builds");
        Vec::new()
    })
}

/// `Key backup` restore (§2): the same parameters on the open path.
fn scenario_key_backup_restore() -> Scenario {
    let plaintext = backup_plaintext();
    let params = backup_create_params(&plaintext);
    let mut rng = sequence_random();
    let payload = create_key_backup(&mut rng, &params).expect("restore fixture builds");
    run_scenario(|| {
        decrypt_key_backup(&payload, BACKUP_PASSWORD).expect("backup opens");
        Vec::new()
    })
}

/// `Key backup` KDF on its own (§2: "KDF отдельно").
fn scenario_key_backup_kdf() -> Scenario {
    let salt = [0xAB_u8; 16];
    let password = BACKUP_PASSWORD.as_bytes();
    run_scenario(|| {
        crypto_pwhash(
            32,
            password,
            &salt,
            KEY_BACKUP_KDF_ITERATIONS,
            KEY_BACKUP_KDF_MEMORY_KIB * 1024,
            PWHASH_ALG_ARGON2ID13,
        )
        .expect("kdf succeeds");
        Vec::new()
    })
}

// ── Device recovery fixtures and scenarios ────────────────────────────────────

const DEVICE_USER: &str = "11111111-1111-4111-8111-111111111111";
const SOURCE_DEVICE: &str = "22222222-2222-4222-8222-222222222222";
const TARGET_DEVICE: &str = "33333333-3333-4333-8333-333333333333";
const RECOVERY_REQUEST: &str = "44444444-4444-4444-8444-444444444444";

fn device_recovery_payload() -> FscpDeviceRecoveryPayload {
    FscpDeviceRecoveryPayload {
        key_epochs: (0..DEVICE_RECOVERY_EPOCHS)
            .map(|index| FscpDeviceRecoveryEpoch {
                key_epoch_id: uuid_by_index(index as u128).to_string(),
                root_key_base64_url: base64url::encode(&[index as u8; 32]),
                epoch_account_identity_private_key_base64_url: base64url::encode(
                    &[index as u8; 64],
                ),
                epoch_account_identity_public_key_base64_url: base64url::encode(&[index as u8; 32]),
                conversation_key_backups: Vec::new(),
            })
            .collect(),
    }
}

/// `Device recovery` build (§2): D2D envelope with 64 epochs.
fn scenario_device_recovery_build() -> Scenario {
    let source_signing = Ed25519Keypair::from_seed(&[0x11_u8; 32]);
    let source_secret = source_signing.secret_key_bytes();
    let target_agreement = X25519SecretKey::from_bytes([0x22_u8; 32]);
    let target_public = *target_agreement.public_key().as_bytes();
    let payload = device_recovery_payload();

    run_scenario(|| {
        let mut rng = sequence_random();
        build_device_recovery_envelope(
            &mut rng,
            &BuildDeviceRecoveryEnvelopeParams {
                recovery_request_id: RECOVERY_REQUEST,
                user_uuid: DEVICE_USER,
                source_device_uuid: SOURCE_DEVICE,
                target_device_uuid: TARGET_DEVICE,
                target_device_agreement_public_key: &target_public,
                source_device_signing_private_key: source_secret.as_slice(),
                payload: &payload,
            },
        )
        .expect("device recovery envelope builds");
        Vec::new()
    })
}

/// `Device recovery` open (§2): verify + unwrap + validate the 64-epoch payload.
fn scenario_device_recovery_open() -> Scenario {
    let source_signing = Ed25519Keypair::from_seed(&[0x11_u8; 32]);
    let source_secret = source_signing.secret_key_bytes();
    let target_agreement = X25519SecretKey::from_bytes([0x22_u8; 32]);
    let target_public = *target_agreement.public_key().as_bytes();
    let payload = device_recovery_payload();

    let mut rng = sequence_random();
    let envelope = build_device_recovery_envelope(
        &mut rng,
        &BuildDeviceRecoveryEnvelopeParams {
            recovery_request_id: RECOVERY_REQUEST,
            user_uuid: DEVICE_USER,
            source_device_uuid: SOURCE_DEVICE,
            target_device_uuid: TARGET_DEVICE,
            target_device_agreement_public_key: &target_public,
            source_device_signing_private_key: source_secret.as_slice(),
            payload: &payload,
        },
    )
    .expect("device recovery fixture builds");
    let expectations = DeviceRecoveryExpectations {
        recovery_request_id: RECOVERY_REQUEST,
        user_uuid: DEVICE_USER,
        target_device_uuid: TARGET_DEVICE,
        source_device_uuid: Some(SOURCE_DEVICE),
    };

    run_scenario(|| {
        open_device_recovery_envelope(&OpenDeviceRecoveryEnvelopeParams {
            envelope: &envelope,
            expected: &expectations,
            source_device_signing_public_key: source_signing.public_key().as_bytes(),
            target_device_agreement_private_key: target_agreement.as_bytes(),
        })
        .expect("device recovery envelope opens");
        Vec::new()
    })
}

// ── Organizer fixtures and scenarios ──────────────────────────────────────────

fn organizer_fixture() -> (Uuid, String, [u8; 32], Vec<u8>, Value) {
    let owner_uuid = uuid_by_index(0);
    let mut rng = sequence_random();
    let owner_agreement = rand_bytes::<32>(&mut rng);
    let owner_seed = rand_bytes::<32>(&mut rng);
    let owner_signing = Ed25519Keypair::from_seed(&owner_seed);
    let mut signing_private = owner_seed.to_vec();
    signing_private.extend_from_slice(owner_signing.public_key().as_bytes());

    let entities: Vec<Value> = (0..FSCP_ORGANIZER_MAX_ENTITIES)
        .map(|index| {
            json!({
                "id": format!("fld_{index}"),
                "kind": if index % 2 == 0 { "folder" } else { "group" },
                "label": format!("Entity {index}"),
                "icon": "briefcase-outline",
                "memberPeerUuids": [uuid_by_index(index as u128).to_string()],
                "memberConversationUuids": [uuid_by_index(1000 + index as u128).to_string()],
                "createdAtMs": NOW_MS,
            })
        })
        .collect();
    let state = json!({
        "type": "chat-organizer",
        "version": 1,
        "entities": entities,
        "archivedByPeer": { "cccccccc-cccc-4ccc-8ccc-cccccccccccc": true },
        "mutedByPeer": {},
        "archivedByConversation": { "11111111-2222-4333-8444-555555555555": true },
        "mutedByConversation": {},
        "clientUpdatedAt": UPDATED_AT,
    });

    (
        owner_uuid,
        owner_uuid.to_string(),
        owner_agreement,
        signing_private,
        state,
    )
}

/// `Organizer` build (§2) at the kernel's 64-entity cap.
fn scenario_organizer_build() -> Scenario {
    let (owner_uuid, _viewer, owner_agreement, signing_private, state) = organizer_fixture();
    let params = BuildFscpOrganizerWireEnvelopeParams {
        owner_user_uuid: owner_uuid,
        owner_agreement_private_key: owner_agreement,
        owner_signing_private_key: &signing_private,
        revision: 1,
        state: &state,
        updated_at: UPDATED_AT,
        now_ms: NOW_MS,
    };
    run_scenario(|| {
        let mut rng = sequence_random();
        build_fscp_organizer_wire_envelope(&mut rng, &params).expect("organizer builds");
        Vec::new()
    })
}

/// `Organizer` decrypt (§2) at the kernel's 64-entity cap.
fn scenario_organizer_decrypt() -> Scenario {
    let (owner_uuid, viewer, owner_agreement, signing_private, state) = organizer_fixture();
    let params = BuildFscpOrganizerWireEnvelopeParams {
        owner_user_uuid: owner_uuid,
        owner_agreement_private_key: owner_agreement,
        owner_signing_private_key: &signing_private,
        revision: 1,
        state: &state,
        updated_at: UPDATED_AT,
        now_ms: NOW_MS,
    };
    let mut rng = sequence_random();
    let wire =
        build_fscp_organizer_wire_envelope(&mut rng, &params).expect("organizer fixture builds");
    let fallback = FscpOrganizerNormalizeFallback {
        created_at_ms: NOW_MS,
        client_updated_at: UPDATED_AT,
    };
    run_scenario(|| {
        decrypt_fscp_organizer_wire_envelope(&DecryptFscpOrganizerWireEnvelopeParams {
            wire: &wire,
            owner_user_uuid: &viewer,
            agreement_private_key: &owner_agreement,
            normalize_fallback: fallback,
        })
        .expect("organizer opens");
        Vec::new()
    })
}

// ── Registry and entry point ──────────────────────────────────────────────────

type Runner = fn() -> Scenario;

/// `(name, runner, ops_per_iteration)`. `ops` is `None` for whole-iteration scenarios.
const SCENARIOS: &[(&str, Runner, Option<u64>)] = &[
    (
        "crypto.x25519_scalarmult",
        scenario_crypto_scalarmult,
        Some(CRYPTO_OPS as u64),
    ),
    (
        "crypto.ed25519_sign",
        scenario_crypto_ed25519_sign,
        Some(CRYPTO_OPS as u64),
    ),
    (
        "crypto.ed25519_verify",
        scenario_crypto_ed25519_verify,
        Some(CRYPTO_OPS as u64),
    ),
    (
        "crypto.xchacha20poly1305_seal",
        scenario_crypto_seal,
        Some(CRYPTO_OPS as u64),
    ),
    (
        "crypto.xchacha20poly1305_open",
        scenario_crypto_open,
        Some(CRYPTO_OPS as u64),
    ),
    (
        "crypto.hkdf_derive",
        scenario_crypto_hkdf,
        Some(CRYPTO_OPS as u64),
    ),
    (
        "ratchet.step",
        scenario_ratchet_step,
        Some(RATCHET_STEPS as u64),
    ),
    ("group.fan_out_128", scenario_group_fan_out, None),
    ("key_backup.create", scenario_key_backup_create, None),
    ("key_backup.restore", scenario_key_backup_restore, None),
    ("key_backup.kdf_argon2id", scenario_key_backup_kdf, None),
    (
        "device_recovery.build",
        scenario_device_recovery_build,
        None,
    ),
    ("device_recovery.open", scenario_device_recovery_open, None),
    ("organizer.build", scenario_organizer_build, None),
    ("organizer.decrypt", scenario_organizer_decrypt, None),
];

fn cpu_identifier() -> String {
    for key in ["PROCESSOR_IDENTIFIER", "PROCESSOR_ARCHITECTURE"] {
        if let Ok(value) = std::env::var(key)
            && !value.trim().is_empty()
        {
            return value;
        }
    }
    String::from("unknown")
}

fn selected(filters: &[String]) -> Vec<(&'static str, Runner, Option<u64>)> {
    SCENARIOS
        .iter()
        .copied()
        .filter(|(name, _, _)| {
            filters.is_empty() || filters.iter().any(|f| name.contains(f.as_str()))
        })
        .collect()
}

fn main() {
    let filters: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .collect();
    let scenarios = selected(&filters);
    assert!(
        !scenarios.is_empty(),
        "no scenario matched {:?}; known: {:?}",
        filters,
        SCENARIOS
            .iter()
            .map(|(name, _, _)| *name)
            .collect::<Vec<_>>()
    );

    println!("fscp_perf — FSCP P2 exit performance harness");
    println!(
        "os={} arch={} cpu={}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        cpu_identifier()
    );
    println!("warmup={WARMUP} iterations, measure={MEASURE} iterations, unit=ms");
    if !filters.is_empty() {
        println!("filter={filters:?}");
    }
    println!();
    println!(
        "{:<34} {:>10} {:>10} {:>10} {:>8}",
        "scenario", "p50_ms", "p95_ms", "p99_ms", "count"
    );

    let mut json_scenarios = Vec::new();
    for (name, runner, ops) in scenarios {
        let scenario = runner();
        let iteration = scenario.iteration;
        println!(
            "{:<34} {:>10.4} {:>10.4} {:>10.4} {:>8}",
            name,
            ms(iteration.p50),
            ms(iteration.p95),
            ms(iteration.p99),
            iteration.count
        );
        let mut object = serde_json::Map::new();
        object.insert(String::from("scenario"), json!(name));
        object.insert(String::from("iteration"), stats_json(iteration));
        if let Some(per_op) = scenario.per_op {
            println!(
                "{:<34} {:>10.4} {:>10.4} {:>10.4} {:>8}",
                format!("  ↳ per-op ({})", ops.unwrap_or(0)),
                ms(per_op.p50),
                ms(per_op.p95),
                ms(per_op.p99),
                per_op.count
            );
            object.insert(String::from("per_op"), stats_json(per_op));
        }
        if let Some(ops) = ops {
            object.insert(String::from("ops_per_iteration"), json!(ops));
        }
        json_scenarios.push(Value::Object(object));
    }

    let report = json!({
        "meta": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "cpu": cpu_identifier(),
            "warmup_iterations": WARMUP,
            "measure_iterations": MEASURE,
            "unit": "ms",
            "crypto_ops_per_iteration": CRYPTO_OPS,
            "ratchet_steps_per_iteration": RATCHET_STEPS,
            "group_members": GROUP_MEMBERS,
            "device_recovery_epochs": DEVICE_RECOVERY_EPOCHS,
            "organizer_entities": FSCP_ORGANIZER_MAX_ENTITIES,
        },
        "scenarios": json_scenarios,
    });

    println!();
    println!("== json ==");
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("report serializes")
    );
}
