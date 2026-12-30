//! Parity tests ported from `products/fscp/ts/src/key_backup.test.ts`.
//!
//! All seven `it(...)` cases are reproduced one-to-one, plus the unit checks the
//! brief requires: AAD line layout, the epoch-set hash golden, the forced
//! version/kdf/aead defaults and the constant-time hash comparison.
//!
//! Argon2id runs at `memoryKiB = 8`, `iterations = 1` (the libsodium minimum), as
//! in the TypeScript suite: these are unit-test parameters, not production ones.

use serde_json::{Value, json};

use fscp_crypto::aead::{AeadKey, AeadNonce, encrypt as aead_encrypt};
use fscp_crypto::base64url;
use fscp_crypto::pwhash::{PWHASH_ALG_ARGON2ID13, crypto_pwhash};
use fscp_crypto::random::SecureRandom;

use crate::envelope::FscpAead;
use crate::key_backup::{
    CreateKeyBackupParams, CreateRecoveryBackupParams, FscpBackupState, KEY_BACKUP_AAD_DOMAIN_V1,
    KEY_BACKUP_AEAD_NAME, KEY_BACKUP_KDF_ITERATIONS, KEY_BACKUP_KDF_MEMORY_KIB,
    KEY_BACKUP_KDF_NAME, KEY_BACKUP_VERSION, KdfOverrides, KdfParams, KeyBackupAadFields,
    KeyBackupClassification, KeyBackupPayload, KeyBackupPlaintext, KeyEpochBackupEntry,
    KeyEpochStatus, RECOVERY_BACKUP_AAD_DOMAIN_V1, RECOVERY_BACKUP_KDF_ITERATIONS,
    RECOVERY_BACKUP_WORDLIST_ID, RECOVERY_BACKUP_WORDS_COUNT, RecoveryAadFields,
    RecoveryBackupPayload, RecoveryWordlist, assert_epoch_set_integrity, build_key_backup_aad,
    build_recovery_aad, classify_key_backup, compute_epoch_set_hash, constant_time_equal,
    create_key_backup, create_recovery_backup, decrypt_key_backup, decrypt_recovery_backup,
    parse_key_backup_payload, parse_key_backup_plaintext,
};
use crate::resilience::{FscpBackupError, FscpBackupErrorKind};

/// Light Argon2id for unit tests (not production params).
const TEST_MEMORY_KIB: u64 = 8;
const TEST_ITERATIONS: u64 = 1;

const TEST_KDF: KdfOverrides = KdfOverrides {
    memory_kib: Some(TEST_MEMORY_KIB),
    iterations: Some(TEST_ITERATIONS),
};

const USER_UUID: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
const PRIMARY_EPOCH: &str = "11111111-1111-4111-8111-111111111111";

/// Deterministic host CSPRNG: a plain byte counter.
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
    fscp_crypto::random::random_bytes::<N, _>(rng).expect("test rng never fails")
}

fn b64u(fill: u8, len: usize) -> String {
    base64url::encode(&vec![fill; len])
}

/// Stand-in for `bootstrapPlaintextFromLocalMaterial` (deferred to P2-F2c3).
fn sample_plaintext() -> KeyBackupPlaintext {
    KeyBackupPlaintext {
        primary_key_epoch_id: PRIMARY_EPOCH.to_string(),
        key_epochs: vec![KeyEpochBackupEntry {
            key_epoch_id: PRIMARY_EPOCH.to_string(),
            status: KeyEpochStatus::Active,
            root_key_base64_url: b64u(0x11, 32),
            epoch_account_identity_private_key_base64_url: b64u(0x22, 64),
            epoch_account_identity_public_key_base64_url: b64u(0x33, 32),
            conversation_key_backups: vec![crate::key_backup::ConversationKeyBackup {
                conversation_uuid: "22222222-2222-4222-8222-222222222222".to_string(),
                conversation_key_base64_url: b64u(0x44, 32),
                ratchet_state_base64_url: b64u(0x55, 16),
            }],
        }],
    }
}

/// Extra epoch so truncating `keyEpochs` yields a different `epochSetHash`.
fn with_extra_epoch(plaintext: &KeyBackupPlaintext) -> KeyBackupPlaintext {
    let first = &plaintext.key_epochs[0];
    let extra = KeyEpochBackupEntry {
        key_epoch_id: "dddddddd-dddd-dddd-dddd-dddddddddddd".to_string(),
        status: KeyEpochStatus::Retired,
        root_key_base64_url: first.root_key_base64_url.clone(),
        epoch_account_identity_private_key_base64_url: first
            .epoch_account_identity_private_key_base64_url
            .clone(),
        epoch_account_identity_public_key_base64_url: first
            .epoch_account_identity_public_key_base64_url
            .clone(),
        conversation_key_backups: Vec::new(),
    };
    let mut key_epochs = plaintext.key_epochs.clone();
    key_epochs.push(extra);
    KeyBackupPlaintext {
        primary_key_epoch_id: plaintext.primary_key_epoch_id.clone(),
        key_epochs,
    }
}

fn payload_value(payload: &KeyBackupPayload) -> Value {
    serde_json::to_value(payload).expect("key-backup payload serializes")
}

fn recovery_payload_value(payload: &RecoveryBackupPayload) -> Value {
    serde_json::to_value(payload).expect("recovery-backup payload serializes")
}

fn expect_malformed<T: std::fmt::Debug>(result: Result<T, FscpBackupError>) {
    let error = result.expect_err("expected a malformed backup error");
    assert_eq!(
        error.kind(),
        FscpBackupErrorKind::Malformed,
        "{}",
        error.message()
    );
    assert_ne!(error.kind(), FscpBackupErrorKind::AeadAuthFailed);
}

/// Low-level password ciphertext with intentional outer/plaintext commitment skew.
fn encrypt_password_backup_skewed(
    password: &str,
    plaintext_json: &str,
    outer_primary_key_epoch_id: &str,
    outer_epoch_set_hash_base64_url: &str,
    backup_key_id: &str,
) -> KeyBackupPayload {
    const BACKUP_REVISION: u64 = 1;
    const EPOCH_SET_REVISION: u64 = 2;

    let mut rng = sequence_random();
    let salt: [u8; 16] = rand_bytes(&mut rng);
    let salt_base64_url = base64url::encode(&salt);
    let wrap_key = crypto_pwhash(
        32,
        password.as_bytes(),
        &salt,
        TEST_ITERATIONS,
        TEST_MEMORY_KIB * 1024,
        PWHASH_ALG_ARGON2ID13,
    )
    .expect("test KDF parameters are valid");
    let nonce: [u8; 24] = rand_bytes(&mut rng);
    let aad = build_key_backup_aad(&KeyBackupAadFields {
        user_uuid: USER_UUID,
        backup_revision: BACKUP_REVISION,
        backup_key_id,
        primary_key_epoch_id: outer_primary_key_epoch_id,
        epoch_set_revision: EPOCH_SET_REVISION,
        epoch_set_hash_base64_url: outer_epoch_set_hash_base64_url,
        kdf_salt_base64_url: &salt_base64_url,
    });
    let ciphertext = aead_encrypt(
        &AeadKey::from_slice(&wrap_key).expect("32-byte wrap key"),
        &AeadNonce::from_bytes(nonce),
        Some(aad.as_bytes()),
        plaintext_json.as_bytes(),
    )
    .expect("encrypt succeeds");

    let payload = KeyBackupPayload {
        version: KEY_BACKUP_VERSION,
        backup_revision: BACKUP_REVISION,
        backup_key_id: backup_key_id.to_string(),
        user_uuid: USER_UUID.to_string(),
        primary_key_epoch_id: outer_primary_key_epoch_id.to_string(),
        epoch_set_revision: EPOCH_SET_REVISION,
        epoch_set_hash_base64_url: outer_epoch_set_hash_base64_url.to_string(),
        kdf: KdfParams {
            name: KEY_BACKUP_KDF_NAME.to_string(),
            memory_kib: TEST_MEMORY_KIB,
            iterations: TEST_ITERATIONS,
            parallelism: 1,
            salt_base64_url,
        },
        aead: FscpAead {
            name: KEY_BACKUP_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(&nonce),
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
    };
    // The TS helper returns through `parseKeyBackupPayload`; keep the same path.
    parse_key_backup_payload(&payload_value(&payload)).expect("skewed payload parses")
}

/// Recovery counterpart of [`encrypt_password_backup_skewed`].
fn encrypt_recovery_backup_skewed(
    recovery_phrase: &str,
    plaintext_json: &str,
    outer_primary_key_epoch_id: &str,
    outer_epoch_set_hash_base64_url: &str,
) -> RecoveryBackupPayload {
    const RECOVERY_REVISION: u64 = 1;
    const EPOCH_SET_REVISION: u64 = 2;
    const RECOVERY_KEY_ID: &str = "ffffffff-ffff-ffff-ffff-ffffffffffff";

    let mut rng = sequence_random();
    let salt: [u8; 16] = rand_bytes(&mut rng);
    let salt_base64_url = base64url::encode(&salt);
    let wrap_key = crypto_pwhash(
        32,
        recovery_phrase.as_bytes(),
        &salt,
        TEST_ITERATIONS,
        TEST_MEMORY_KIB * 1024,
        PWHASH_ALG_ARGON2ID13,
    )
    .expect("test KDF parameters are valid");
    let nonce: [u8; 24] = rand_bytes(&mut rng);
    let aad = build_recovery_aad(&RecoveryAadFields {
        user_uuid: USER_UUID,
        recovery_revision: RECOVERY_REVISION,
        recovery_key_id: RECOVERY_KEY_ID,
        primary_key_epoch_id: outer_primary_key_epoch_id,
        epoch_set_revision: EPOCH_SET_REVISION,
        epoch_set_hash_base64_url: outer_epoch_set_hash_base64_url,
        kdf_salt_base64_url: &salt_base64_url,
    });
    let ciphertext = aead_encrypt(
        &AeadKey::from_slice(&wrap_key).expect("32-byte wrap key"),
        &AeadNonce::from_bytes(nonce),
        Some(aad.as_bytes()),
        plaintext_json.as_bytes(),
    )
    .expect("encrypt succeeds");

    RecoveryBackupPayload {
        version: KEY_BACKUP_VERSION,
        recovery_revision: RECOVERY_REVISION,
        recovery_key_id: RECOVERY_KEY_ID.to_string(),
        user_uuid: USER_UUID.to_string(),
        primary_key_epoch_id: outer_primary_key_epoch_id.to_string(),
        epoch_set_revision: EPOCH_SET_REVISION,
        epoch_set_hash_base64_url: outer_epoch_set_hash_base64_url.to_string(),
        wordlist: RecoveryWordlist {
            id: "test".to_string(),
            words_count: 24,
        },
        kdf: KdfParams {
            name: KEY_BACKUP_KDF_NAME.to_string(),
            memory_kib: TEST_MEMORY_KIB,
            iterations: TEST_ITERATIONS,
            parallelism: 1,
            salt_base64_url,
        },
        aead: FscpAead {
            name: KEY_BACKUP_AEAD_NAME.to_string(),
            nonce_base64_url: base64url::encode(&nonce),
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
    }
}

// ── The seven ported TS cases ────────────────────────────────────────────────

#[test]
fn roundtrips_backup_with_string_aead_additional_data() {
    // TS: "roundtrips backup with string AEAD additional data (RN-compatible)".
    let mut rng = sequence_random();
    let plaintext = sample_plaintext();

    let backup = create_key_backup(
        &mut rng,
        &CreateKeyBackupParams {
            user_uuid: USER_UUID,
            password: "test-password-123",
            plaintext: &plaintext,
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
            kdf: Some(TEST_KDF),
        },
    )
    .expect("backup builds");

    let parsed = parse_key_backup_payload(&payload_value(&backup)).expect("backup parses");
    let restored = decrypt_key_backup(&parsed, "test-password-123").expect("password opens");

    assert_eq!(
        restored.primary_key_epoch_id,
        plaintext.primary_key_epoch_id
    );
    assert_eq!(restored.key_epochs.len(), 1);
    assert_eq!(restored, plaintext);
}

#[test]
fn rejects_wrong_password() {
    let mut rng = sequence_random();
    let plaintext = sample_plaintext();
    let backup = create_key_backup(
        &mut rng,
        &CreateKeyBackupParams {
            user_uuid: USER_UUID,
            password: "right",
            plaintext: &plaintext,
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "cccccccc-cccc-cccc-cccc-cccccccccccc",
            kdf: Some(TEST_KDF),
        },
    )
    .expect("backup builds");

    let parsed = parse_key_backup_payload(&payload_value(&backup)).expect("backup parses");
    let error = decrypt_key_backup(&parsed, "wrong").expect_err("wrong password must fail");
    assert_eq!(error.kind(), FscpBackupErrorKind::AeadAuthFailed);
    assert!(
        error.message().contains("Неверный пароль"),
        "{}",
        error.message()
    );
}

#[test]
fn password_decrypt_truncated_epochs_is_malformed() {
    // TS: "password decrypt: truncated keyEpochs vs full epochSetHash → malformed
    // (not aead_auth_failed)".
    let base = sample_plaintext();
    let full = with_extra_epoch(&base);
    let truncated = KeyBackupPlaintext {
        primary_key_epoch_id: full.primary_key_epoch_id.clone(),
        key_epochs: full.key_epochs[..1].to_vec(),
    };
    let full_hash = compute_epoch_set_hash(&full.key_epochs).expect("hash computes");
    assert_ne!(
        compute_epoch_set_hash(&truncated.key_epochs).expect("hash computes"),
        full_hash
    );

    let password = "commitment-mismatch-password";
    let payload = encrypt_password_backup_skewed(
        password,
        &serde_json::to_string(&truncated).expect("plaintext serializes"),
        &full.primary_key_epoch_id,
        &full_hash,
        "eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee",
    );

    expect_malformed(decrypt_key_backup(&payload, password));
}

#[test]
fn password_decrypt_primary_epoch_mismatch_is_malformed() {
    let plaintext = sample_plaintext();
    let hash = compute_epoch_set_hash(&plaintext.key_epochs).expect("hash computes");
    let outer_primary = "cccccccc-cccc-cccc-cccc-cccccccccccc";
    assert_ne!(plaintext.primary_key_epoch_id, outer_primary);

    let password = "primary-mismatch-password";
    let payload = encrypt_password_backup_skewed(
        password,
        &serde_json::to_string(&plaintext).expect("plaintext serializes"),
        outer_primary,
        &hash,
        "dddddddd-dddd-dddd-dddd-dddddddddddd",
    );

    expect_malformed(decrypt_key_backup(&payload, password));
}

#[test]
fn assert_epoch_set_integrity_missing_epochs_is_malformed() {
    // TS: "assertEpochSetIntegrity: missing keyEpochs → malformed (not TypeError)".
    // A plaintext without `keyEpochs` cannot exist in the typed model, so the
    // missing field is rejected where the SoT first touches it — parsing.
    let raw = json!({ "primaryKeyEpochId": USER_UUID });
    let error = parse_key_backup_plaintext(&raw).expect_err("keyEpochs is required");
    assert_eq!(error.kind(), FscpBackupErrorKind::Malformed);
    assert!(error.message().contains("keyEpochs"), "{}", error.message());

    // An empty epoch set must fail the commitment check instead of panicking.
    let plaintext = KeyBackupPlaintext {
        primary_key_epoch_id: USER_UUID.to_string(),
        key_epochs: Vec::new(),
    };
    expect_malformed(assert_epoch_set_integrity(
        &plaintext,
        "any-hash",
        &plaintext.primary_key_epoch_id,
    ));
}

#[test]
fn classify_missing_epochs_after_aead_is_malformed() {
    // TS: "classifyKeyBackup: missing keyEpochs after AEAD → malformed (not unreadable)".
    let plaintext = sample_plaintext();
    let hash = compute_epoch_set_hash(&plaintext.key_epochs).expect("hash computes");
    let password = "missing-epochs-password";
    // Intentional tamper: keyEpochs omitted → must classify as malformed.
    let skewed_body = json!({ "primaryKeyEpochId": plaintext.primary_key_epoch_id });
    let payload = encrypt_password_backup_skewed(
        password,
        &skewed_body.to_string(),
        &plaintext.primary_key_epoch_id,
        &hash,
        "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaa01",
    );

    let classification = classify_key_backup(&payload_value(&payload), password);
    match classification {
        KeyBackupClassification::Malformed { reason } => {
            assert!(reason.contains("keyEpochs"), "{reason}");
        }
        other => panic!("expected malformed, got {other:?}"),
    }
}

#[test]
fn recovery_decrypt_truncated_epochs_is_malformed() {
    // TS: "recovery decrypt: truncated keyEpochs vs full epochSetHash →
    // malformed (not aead_auth_failed)".
    let base = sample_plaintext();
    let full = with_extra_epoch(&base);
    let truncated = KeyBackupPlaintext {
        primary_key_epoch_id: full.primary_key_epoch_id.clone(),
        key_epochs: full.key_epochs[..1].to_vec(),
    };
    let full_hash = compute_epoch_set_hash(&full.key_epochs).expect("hash computes");
    assert_ne!(
        compute_epoch_set_hash(&truncated.key_epochs).expect("hash computes"),
        full_hash
    );

    let recovery_phrase = "commitment mismatch recovery phrase";
    let payload = encrypt_recovery_backup_skewed(
        recovery_phrase,
        &serde_json::to_string(&truncated).expect("plaintext serializes"),
        &full.primary_key_epoch_id,
        &full_hash,
    );

    expect_malformed(decrypt_recovery_backup(&payload, recovery_phrase));
}

// ── Layout, golden and default checks ────────────────────────────────────────

#[test]
fn key_backup_aad_line_layout_is_pinned() {
    let aad = build_key_backup_aad(&KeyBackupAadFields {
        user_uuid: USER_UUID,
        backup_revision: 1,
        backup_key_id: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
        primary_key_epoch_id: PRIMARY_EPOCH,
        epoch_set_revision: 2,
        epoch_set_hash_base64_url: "hash",
        kdf_salt_base64_url: "salt",
    });
    assert_eq!(
        aad,
        "flora.messaging.key-backup.v1 | aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa | 1 | bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb | 11111111-1111-4111-8111-111111111111 | 2 | hash | salt"
    );
    assert_eq!(KEY_BACKUP_AAD_DOMAIN_V1, "flora.messaging.key-backup.v1");
}

#[test]
fn recovery_aad_line_layout_is_pinned() {
    let aad = build_recovery_aad(&RecoveryAadFields {
        user_uuid: USER_UUID,
        recovery_revision: 3,
        recovery_key_id: "ffffffff-ffff-ffff-ffff-ffffffffffff",
        primary_key_epoch_id: PRIMARY_EPOCH,
        epoch_set_revision: 4,
        epoch_set_hash_base64_url: "hash",
        kdf_salt_base64_url: "salt",
    });
    assert_eq!(
        aad,
        "flora.messaging.recovery-backup.v1 | aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa | 3 | ffffffff-ffff-ffff-ffff-ffffffffffff | 11111111-1111-4111-8111-111111111111 | 4 | hash | salt"
    );
    assert_eq!(
        RECOVERY_BACKUP_AAD_DOMAIN_V1,
        "flora.messaging.recovery-backup.v1"
    );
    // The wordlist is not bound by the SoT's recovery AAD.
    assert!(!aad.contains("wordlist"));
}

#[test]
fn epoch_set_hash_matches_the_json_stringify_golden() {
    let epochs = vec![KeyEpochBackupEntry {
        key_epoch_id: PRIMARY_EPOCH.to_string(),
        status: KeyEpochStatus::Active,
        root_key_base64_url: "not-hashed".to_string(),
        epoch_account_identity_private_key_base64_url: "not-hashed".to_string(),
        epoch_account_identity_public_key_base64_url: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
            .to_string(),
        conversation_key_backups: Vec::new(),
    }];

    // `JSON.stringify([{ keyEpochId, status, epochAccountIdentityPublicKeyBase64Url }])`
    // — declaration order, not canonical (key-sorted) order.
    assert_eq!(
        compute_epoch_set_hash(&epochs).expect("hash computes"),
        "u5xJYuwSK5h_fFmAXZ8WPN2Wc3DjmzbAgiSKJcfKfvw"
    );
    // The commitment must ignore fields outside the three it covers.
    let mut other = epochs.clone();
    other[0].root_key_base64_url = "different".to_string();
    assert_eq!(
        compute_epoch_set_hash(&other).expect("hash computes"),
        compute_epoch_set_hash(&epochs).expect("hash computes")
    );
}

#[test]
fn parse_forces_version_kdf_and_aead_defaults() {
    // PascalCase response with no numeric kdf fields and version 7.
    let raw = json!({
        "Version": 7,
        "BackupRevision": 3,
        "BackupKeyId": "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
        "UserUuid": "  aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa  ",
        "PrimaryKeyEpochId": PRIMARY_EPOCH,
        "EpochSetRevision": 4,
        "EpochSetHashBase64Url": "hash",
        "Kdf": { "SaltBase64Url": "salt" },
        "Aead": { "NonceBase64Url": "nonce" },
        "CiphertextBase64Url": "ciphertext"
    });
    let payload = parse_key_backup_payload(&raw).expect("PascalCase payload parses");

    assert_eq!(payload.version, KEY_BACKUP_VERSION);
    assert_eq!(payload.version, 1);
    assert_eq!(payload.user_uuid, USER_UUID, "id fields are trimmed");
    assert_eq!(payload.backup_revision, 3);
    assert_eq!(payload.epoch_set_revision, 4);
    assert_eq!(payload.kdf.name, "argon2id");
    assert_eq!(payload.aead.name, "xchacha20-poly1305");
    assert_eq!(payload.kdf.memory_kib, 0);
    assert_eq!(payload.kdf.iterations, 0);
    assert_eq!(payload.kdf.parallelism, 1);

    // camelCase `version: 2` is pinned to 1 as well.
    let mut camel = raw.clone();
    camel["version"] = json!(2);
    assert_eq!(
        parse_key_backup_payload(&camel)
            .expect("camelCase payload parses")
            .version,
        1
    );

    // The production defaults live in the create path.
    assert_eq!(KEY_BACKUP_KDF_MEMORY_KIB, 65_536);
    assert_eq!(KEY_BACKUP_KDF_ITERATIONS, 3);
    assert_eq!(RECOVERY_BACKUP_KDF_ITERATIONS, 4);
    assert_eq!(RECOVERY_BACKUP_WORDLIST_ID, "flora-recovery-en-v1");
    assert_eq!(RECOVERY_BACKUP_WORDS_COUNT, 12);
}

#[test]
fn incomplete_payloads_are_malformed_never_aead_auth_failed() {
    let missing_field = json!({
        "backupRevision": 1,
        "backupKeyId": "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
        "userUuid": USER_UUID,
        "primaryKeyEpochId": PRIMARY_EPOCH,
        "epochSetRevision": 1,
        "epochSetHashBase64Url": "hash",
        "kdf": { "saltBase64Url": "salt" },
        "aead": { "nonceBase64Url": "nonce" }
        // ciphertextBase64Url missing
    });
    let error = parse_key_backup_payload(&missing_field).expect_err("incomplete payload rejected");
    assert_eq!(error.kind(), FscpBackupErrorKind::Malformed);
    assert!(
        error.to_string().contains("Некорректный payload"),
        "{error}"
    );

    // Not an object / missing kdf-aead take the same path.
    for raw in [json!("fscp"), json!({}), json!({ "kdf": {}, "aead": {} })] {
        let error = parse_key_backup_payload(&raw).expect_err("payload rejected");
        assert_eq!(error.kind(), FscpBackupErrorKind::Malformed);
        assert!(
            error.to_string().contains("Некорректный payload"),
            "{error}"
        );
    }
}

#[test]
fn plaintext_json_field_order_matches_the_typescript_layout() {
    // `JSON.stringify(plaintext)` — declaration order, acronyms intact.
    let expected = format!(
        r#"{{"primaryKeyEpochId":"{PRIMARY_EPOCH}","keyEpochs":[{{"keyEpochId":"{PRIMARY_EPOCH}","status":"active","rootKeyBase64Url":"{}","epochAccountIdentityPrivateKeyBase64Url":"{}","epochAccountIdentityPublicKeyBase64Url":"{}","conversationKeyBackups":[{{"conversationUuid":"22222222-2222-4222-8222-222222222222","conversationKeyBase64Url":"{}","ratchetStateBase64Url":"{}"}}]}}]}}"#,
        b64u(0x11, 32),
        b64u(0x22, 64),
        b64u(0x33, 32),
        b64u(0x44, 32),
        b64u(0x55, 16),
    );
    assert_eq!(
        serde_json::to_string(&sample_plaintext()).expect("plaintext serializes"),
        expected
    );
}

#[test]
fn payload_json_field_order_and_kdf_names_match_the_typescript_layout() {
    let mut rng = sequence_random();
    let plaintext = sample_plaintext();
    let backup = create_key_backup(
        &mut rng,
        &CreateKeyBackupParams {
            user_uuid: USER_UUID,
            password: "field-order-password",
            plaintext: &plaintext,
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
            kdf: Some(TEST_KDF),
        },
    )
    .expect("backup builds");
    let json = serde_json::to_string(&backup).expect("payload serializes");

    let prefix = format!(
        r#"{{"version":1,"backupRevision":1,"backupKeyId":"bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb","userUuid":"{USER_UUID}","primaryKeyEpochId":"{PRIMARY_EPOCH}","epochSetRevision":1,"epochSetHashBase64Url":""#
    );
    assert!(json.starts_with(&prefix), "{json}");
    assert!(
        json.contains(
            r#"","kdf":{"name":"argon2id","memoryKiB":8,"iterations":1,"parallelism":1,"saltBase64Url":""#
        ),
        "{json}"
    );
    assert!(
        json.contains(r#""},"aead":{"name":"xchacha20-poly1305","nonceBase64Url":""#),
        "{json}"
    );
    assert!(json.contains(r#""},"ciphertextBase64Url":""#), "{json}");
}

#[test]
fn constant_time_hash_comparison_accepts_equal_and_rejects_a_mismatch() {
    assert!(constant_time_equal(b"hash", b"hash"));
    assert!(!constant_time_equal(b"hash", b"hasH"));
    assert!(!constant_time_equal(b"hash", b"hashlonger"));
}

// ── Additional coverage: recovery create, kdf_failed mapping, state strings ──

#[test]
fn roundtrips_recovery_backup_and_trims_the_phrase() {
    let mut rng = sequence_random();
    let plaintext = sample_plaintext();
    let backup = create_recovery_backup(
        &mut rng,
        &CreateRecoveryBackupParams {
            user_uuid: USER_UUID,
            recovery_phrase: "  alpha beta gamma  ",
            plaintext: &plaintext,
            recovery_revision: 1,
            epoch_set_revision: 1,
            recovery_key_id: "ffffffff-ffff-ffff-ffff-ffffffffffff",
            wordlist_id: None,
            words_count: None,
            kdf: Some(TEST_KDF),
        },
    )
    .expect("recovery backup builds");

    assert_eq!(backup.wordlist.id, RECOVERY_BACKUP_WORDLIST_ID);
    assert_eq!(backup.wordlist.words_count, RECOVERY_BACKUP_WORDS_COUNT);
    assert_eq!(backup.kdf.iterations, TEST_ITERATIONS);
    assert!(
        parse_key_backup_payload(&recovery_payload_value(&backup)).is_err(),
        "a recovery payload is not a password payload"
    );

    let restored =
        decrypt_recovery_backup(&backup, "alpha beta gamma").expect("trimmed phrase opens");
    assert_eq!(restored, plaintext);

    let error = decrypt_recovery_backup(&backup, "wrong phrase").expect_err("wrong phrase fails");
    assert_eq!(error.kind(), FscpBackupErrorKind::AeadAuthFailed);
    assert!(
        error.message().contains("Неверная фраза"),
        "{}",
        error.message()
    );
}

#[test]
fn decrypt_reports_kdf_failed_for_an_unusable_salt() {
    let mut rng = sequence_random();
    let plaintext = sample_plaintext();
    let mut backup = create_key_backup(
        &mut rng,
        &CreateKeyBackupParams {
            user_uuid: USER_UUID,
            password: "kdf-failure-password",
            plaintext: &plaintext,
            backup_revision: 1,
            epoch_set_revision: 1,
            backup_key_id: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
            kdf: Some(TEST_KDF),
        },
    )
    .expect("backup builds");
    // Three bytes instead of the 16 Argon2id requires.
    backup.kdf.salt_base64_url = "AAAA".to_string();

    let error = decrypt_key_backup(&backup, "kdf-failure-password").expect_err("KDF fails");
    assert_eq!(error.kind(), FscpBackupErrorKind::KdfFailed);
    assert!(
        error.message().contains("KDF резервной копии не выполнен"),
        "{}",
        error.message()
    );
    assert_eq!(
        classify_key_backup(&payload_value(&backup), "kdf-failure-password"),
        KeyBackupClassification::KdfFailed
    );
}

#[test]
fn backup_state_strings_are_frozen() {
    assert_eq!(FscpBackupState::Healthy.as_str(), "healthy");
    assert_eq!(FscpBackupState::Missing.as_str(), "missing");
    assert_eq!(FscpBackupState::Unreadable.as_str(), "unreadable");
    assert_eq!(FscpBackupState::Malformed.as_str(), "malformed");
    assert_eq!(FscpBackupState::KdfFailed.as_str(), "kdf_failed");
}
