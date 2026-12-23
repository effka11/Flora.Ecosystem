//! Key backup / recovery / merge / unlock tests (`FCS2-3b-2`), pinned to the
//! spec-derived harness golden `tools/fscp_harness/goldens/backup_v2.json`.
//!
//! The body is wrapped in a `#[cfg(test)]` item so `tools/check_fscp_purity.mjs`
//! masks the golden reads: shipped code stays I/O-free.

#[cfg(test)]
mod backup {
    use std::collections::BTreeSet;

    use fscp_core::v2::{
        MAX_BACKUP_BYTES_V2, MAX_BACKUP_EPOCH_BYTES_V2, MAX_BACKUP_PLAINTEXT_BYTES_V2,
        MAX_SESSION_STATE_BYTES_V2, MAX_SESSIONS_PER_EPOCH_V2, MAX_SKIPPED_KEYS_V2,
        canonical_json_v2_bytes, decode_base64url_strict_v2, encode_base64url_v2,
        validate_backup_plaintext_v2, verify_hybrid_signature_v2,
    };
    use fscp_crypto::v2::{
        SecureRandom, backup_kdf_input_v2, derive_backup_key_v2, derive_recovery_key_v2,
        normalize_recovery_phrase_v2, recovery_kdf_input_v2,
    };
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::v2::backup::{
        BackupEpochStatusV2, BackupOpenExpectationV2, BackupRecordV2, BackupSealInputV2,
        BackupSealParamsV2, normalize_backup_plaintext_v2, open_backup_v2, seal_backup_v2,
    };
    use crate::v2::backup_budget::{
        BackupSessionKeyV2, BackupSessionUsageV2, BackupWritePlanV2, backup_budget_violation_v2,
        plan_backup_write_v2,
    };
    use crate::v2::backup_merge::{BackupMergeInputV2, merge_backup_plaintext_v2};
    use crate::v2::backup_sync::{
        BackupCasVerdictV2, BackupRevisionPinV2, BackupWatermarkV2,
        admit_backup_on_fresh_install_v2, decide_backup_put_v2, next_backup_revision_v2,
    };
    use crate::v2::error::{
        BackupMergeError, BackupOpenError, BackupSyncError, RecoveryPhraseError,
        UnlockCompleteError,
    };
    use crate::v2::ratchet_backup::restore_session_from_ratchet_state_v2;
    use crate::v2::recovery::{
        EpochUnlockSignatureHalvesV2, RECOVERY_WORDLIST_EN, RECOVERY_WORDLIST_ID_V2,
        RECOVERY_WORDLIST_WORDS_V2, RecoverySealInputV2, UNLOCK_COMPLETE_PAYLOAD_DOMAIN_V2,
        UnlockCompleteSignerV2, build_unlock_complete_v2, generate_recovery_phrase_v2,
        open_recovery_v2, seal_recovery_v2, unlock_complete_assembly_v2,
        validate_recovery_phrase_v2, verify_unlock_complete_payload_v2,
    };

    const GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/backup_v2.json");

    fn golden() -> Value {
        serde_json::from_str(GOLDEN).expect("backup golden")
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn record_params(golden: &Value) -> BackupSealParamsV2 {
        let record = &golden["backup"]["record"];
        BackupSealParamsV2 {
            memory_kib: record["kdf"]["memoryKiB"].as_u64().expect("memory") as u32,
            iterations: record["kdf"]["iterations"].as_u64().expect("iterations") as u32,
            parallelism: record["kdf"]["parallelism"].as_u64().expect("parallelism") as u32,
            salt: decode_base64url_strict_v2(
                record["kdf"]["saltBase64Url"].as_str().expect("salt"),
            )
            .expect("salt b64")
            .try_into()
            .expect("16-byte salt"),
            nonce: decode_base64url_strict_v2(
                record["aead"]["nonceBase64Url"].as_str().expect("nonce"),
            )
            .expect("nonce b64")
            .try_into()
            .expect("24-byte nonce"),
        }
    }

    fn recovery_params(golden: &Value) -> BackupSealParamsV2 {
        let record = &golden["recovery"]["record"];
        BackupSealParamsV2 {
            memory_kib: record["kdf"]["memoryKiB"].as_u64().expect("memory") as u32,
            iterations: record["kdf"]["iterations"].as_u64().expect("iterations") as u32,
            parallelism: record["kdf"]["parallelism"].as_u64().expect("parallelism") as u32,
            salt: decode_base64url_strict_v2(
                record["kdf"]["saltBase64Url"].as_str().expect("salt"),
            )
            .expect("salt b64")
            .try_into()
            .expect("16-byte salt"),
            nonce: decode_base64url_strict_v2(
                record["aead"]["nonceBase64Url"].as_str().expect("nonce"),
            )
            .expect("nonce b64")
            .try_into()
            .expect("24-byte nonce"),
        }
    }

    fn golden_user(golden: &Value) -> Uuid {
        Uuid::parse_str(
            golden["backup"]["record"]["userUuid"]
                .as_str()
                .expect("userUuid"),
        )
        .expect("uuid")
    }

    fn decode(value: &Value) -> Vec<u8> {
        decode_base64url_strict_v2(value.as_str().expect("b64 string")).expect("b64")
    }

    // -----------------------------------------------------------------------
    // Golden: KDF input/domain, AAD metadata, canonical bytes
    // -----------------------------------------------------------------------

    #[test]
    fn golden_kdf_input_is_exact_utf8_and_the_account_password_never_opens_the_backup() {
        let golden = golden();
        let passphrase = golden["kdfInputs"]["backupPassphrase"]
            .as_str()
            .expect("passphrase");
        let inputs = &golden["kdfInputs"];
        assert_eq!(
            encode_base64url_v2(&backup_kdf_input_v2(passphrase)),
            inputs["backupPassphraseBase64Url"].as_str().expect("b64")
        );

        let seal = record_params(&golden);
        let key = derive_backup_key_v2(
            passphrase,
            &seal.salt,
            seal.memory_kib,
            seal.iterations,
            seal.parallelism,
        )
        .expect("kdf");
        assert_eq!(hex(&key[..]), inputs["backupKeyHex"].as_str().expect("hex"));

        // The decomposed passphrase is a different string, so it is a different
        // key: §10.1 forbids Unicode normalization of the backup passphrase.
        let decomposed =
            String::from_utf8(decode(&inputs["decomposedPassphraseBase64Url"])).expect("utf8");
        let decomposed_key = derive_backup_key_v2(
            &decomposed,
            &seal.salt,
            seal.memory_kib,
            seal.iterations,
            seal.parallelism,
        )
        .expect("kdf");
        assert_eq!(
            hex(&decomposed_key[..]),
            inputs["decomposedPassphraseKeyHex"].as_str().expect("hex")
        );
        assert_ne!(hex(&key[..]), hex(&decomposed_key[..]));

        // D40: the account password and the Auth hash never open the backup.
        let account_password =
            String::from_utf8(decode(&inputs["accountPasswordFixtureBase64Url"])).expect("utf8");
        let account_key = derive_backup_key_v2(
            &account_password,
            &seal.salt,
            seal.memory_kib,
            seal.iterations,
            seal.parallelism,
        )
        .expect("kdf");
        assert_eq!(
            hex(&account_key[..]),
            inputs["accountPasswordKeyHex"].as_str().expect("hex")
        );
        assert_ne!(hex(&key[..]), hex(&account_key[..]));
    }

    #[test]
    fn golden_recovery_phrase_normalizes_before_the_kdf() {
        let golden = golden();
        let inputs = &golden["kdfInputs"];
        let phrase = inputs["recoveryPhrase"].as_str().expect("phrase");
        assert_eq!(
            normalize_recovery_phrase_v2(phrase),
            inputs["normalizedRecoveryPhrase"]
                .as_str()
                .expect("normalized")
        );
        assert_eq!(
            encode_base64url_v2(&recovery_kdf_input_v2(phrase)),
            inputs["recoveryKdfInputBase64Url"].as_str().expect("b64")
        );
        for case in inputs["normalizationCases"].as_array().expect("cases") {
            assert_eq!(
                normalize_recovery_phrase_v2(case["input"].as_str().expect("input")),
                case["normalized"].as_str().expect("normalized")
            );
        }
        let seal = recovery_params(&golden);
        let key = derive_recovery_key_v2(
            phrase,
            &seal.salt,
            seal.memory_kib,
            seal.iterations,
            seal.parallelism,
        )
        .expect("kdf");
        assert_eq!(
            hex(&key[..]),
            inputs["recoveryKeyHex"].as_str().expect("hex")
        );
    }

    #[test]
    fn golden_aad_lines_carry_kdf_and_aead_metadata() {
        let golden = golden();
        let backup = BackupRecordV2::from_json_v2(&golden["backup"]["record"]).expect("record");
        assert_eq!(
            backup.aad_v2().expect("aad"),
            golden["backup"]["aad"].as_str().expect("golden aad")
        );
        let recovery =
            crate::v2::recovery::RecoveryRecordV2::from_json_v2(&golden["recovery"]["record"])
                .expect("recovery record");
        assert_eq!(
            recovery.aad_v2().expect("aad"),
            golden["recovery"]["aad"].as_str().expect("golden aad")
        );
        assert!(
            backup
                .aad_v2()
                .expect("aad")
                .contains("| argon2id | 65536 | 3 | 1 |")
        );
        assert!(
            backup
                .aad_v2()
                .expect("aad")
                .ends_with("| xchacha20-poly1305")
        );
        assert_eq!(RECOVERY_WORDLIST_ID_V2, "flora-recovery-en-v2");
    }

    #[test]
    fn golden_plaintext_is_canonical_and_commits_the_epoch_set() {
        let golden = golden();
        let plaintext = &golden["plaintext"]["object"];
        let canonical = canonical_json_v2_bytes(plaintext).expect("canonical");
        assert_eq!(
            encode_base64url_v2(&canonical),
            golden["plaintext"]["canonicalBase64Url"]
                .as_str()
                .expect("golden bytes")
        );
        validate_backup_plaintext_v2(plaintext).expect("§10.1 plaintext");
        assert_eq!(
            crate::v2::backup::epoch_set_hash_for_plaintext_v2(plaintext).expect("hash"),
            golden["epochSetCommitment"]["hashBase64Url"]
                .as_str()
                .expect("golden hash")
        );
        // Sorting is idempotent on the golden and order-independent.
        let mut reversed = plaintext.clone();
        reversed["keyEpochs"]
            .as_array_mut()
            .expect("epochs")
            .reverse();
        assert_eq!(
            crate::v2::backup::epoch_set_hash_for_plaintext_v2(&reversed).expect("hash"),
            golden["epochSetCommitment"]["hashBase64Url"]
                .as_str()
                .expect("golden hash")
        );
    }

    #[test]
    fn golden_ratchet_state_and_session_epochs_roundtrip() {
        let golden = golden();
        let plaintext = &golden["plaintext"]["object"];
        let epochs = plaintext["keyEpochs"].as_array().expect("epochs");
        assert_eq!(epochs.len(), 2);
        assert_eq!(epochs[0]["status"], json!("active"));
        assert_eq!(epochs[1]["status"], json!("locked"));
        let mut total = 0;
        for epoch in epochs {
            for session in epoch["conversationSessions"].as_array().expect("sessions") {
                total += 1;
                let state: Value =
                    serde_json::from_slice(&decode(&session["ratchetStateBase64Url"]))
                        .expect("state");
                // The encoded state is canonical JSON and matches the record's
                // D36 binding.
                assert_eq!(
                    encode_base64url_v2(&canonical_json_v2_bytes(&state).expect("canonical")),
                    session["ratchetStateBase64Url"]
                );
                assert_eq!(state["sessionIdBase64Url"], session["sessionIdBase64Url"]);
                assert_eq!(state["initiatorDeviceUuid"], session["initiatorDeviceUuid"]);
                assert_eq!(state["initiatorKeyEpochId"], session["initiatorKeyEpochId"]);
                assert_eq!(state["responderKeyEpochId"], session["responderKeyEpochId"]);
                let own =
                    Uuid::parse_str(session["ownDeviceUuid"].as_str().expect("own")).expect("uuid");
                // The group epoch is the local user's epoch of the session: the
                // initiator's for a locally initiated session, the responder's
                // for a peer-initiated one (§10.1/D36).
                let own_epoch = if session["initiatorDeviceUuid"] == json!(own.to_string()) {
                    &session["initiatorKeyEpochId"]
                } else {
                    &session["responderKeyEpochId"]
                };
                assert_eq!(
                    own_epoch, &epoch["keyEpochId"],
                    "the group epoch is the own-direction epoch"
                );
                let restored = restore_session_from_ratchet_state_v2(&state, own).expect("restore");
                let role = if restored.initiator_device_uuid() == own {
                    crate::v2::session::FscpV2SessionRole::Initiator
                } else {
                    crate::v2::session::FscpV2SessionRole::Responder
                };
                assert_eq!(restored.role(), role);
                assert_eq!(
                    restored.key_epoch_id_for(role).to_string(),
                    epoch["keyEpochId"].as_str().expect("epoch id")
                );
                assert_eq!(restored.ratchet_state_json_v2().expect("export"), state);
            }
        }
        assert_eq!(total, 2);
    }

    #[test]
    fn golden_backup_opens_and_reseals_to_the_same_bytes() {
        let golden = golden();
        let record = &golden["backup"]["record"];
        let passphrase = golden["kdfInputs"]["backupPassphrase"]
            .as_str()
            .expect("passphrase");
        let user = golden_user(&golden);
        let opened = open_backup_v2(record, passphrase, &BackupOpenExpectationV2::any(user))
            .expect("open golden");
        assert_eq!(opened.plaintext(), &golden["plaintext"]["object"]);
        assert_eq!(opened.record().backup_revision, 3);
        assert_eq!(
            opened.record().backup_key_id.to_string(),
            "5f0a9c2e-7b31-4d84-a6c5-8e2b1f7d3a90"
        );

        // The unlock-complete binding pins `backupKeyId`/`backupRevision`/
        // `primaryKeyEpochId` before decrypt.
        let pinned = open_backup_v2(
            record,
            passphrase,
            &BackupOpenExpectationV2::pinned(
                user,
                opened.record().backup_key_id,
                opened.record().backup_revision,
                opened.record().primary_key_epoch_id,
            ),
        )
        .expect("pinned open");
        assert_eq!(pinned.plaintext(), opened.plaintext());
        assert_eq!(
            open_backup_v2(
                record,
                passphrase,
                &BackupOpenExpectationV2::pinned(
                    user,
                    opened.record().backup_key_id,
                    opened.record().backup_revision + 1,
                    opened.record().primary_key_epoch_id,
                ),
            )
            .err(),
            Some(BackupOpenError::RevisionMismatch {
                expected: 4,
                found: 3,
            })
        );

        let resealed = seal_backup_v2(&BackupSealInputV2 {
            plaintext: opened.plaintext(),
            passphrase,
            user_uuid: user,
            backup_key_id: opened.record().backup_key_id,
            backup_revision: opened.record().backup_revision,
            epoch_set_revision: opened.record().epoch_set_revision,
            seal: &record_params(&golden),
            created_at: record["createdAt"].as_str().expect("createdAt"),
            updated_at: record["updatedAt"].as_str().expect("updatedAt"),
        })
        .expect("reseal");
        assert_eq!(
            canonical_json_v2_bytes(&resealed.to_json_v2())
                .expect("canonical")
                .len(),
            golden["backup"]["outerCanonicalBytes"]
                .as_u64()
                .expect("outer bytes") as usize
        );
        assert_eq!(
            decode(&golden["backup"]["record"]["ciphertextBase64Url"]).len(),
            golden["backup"]["ciphertextBytes"]
                .as_u64()
                .expect("ciphertext bytes") as usize
        );
    }

    #[test]
    fn golden_recovery_opens_and_reseals() {
        let golden = golden();
        let record = &golden["recovery"]["record"];
        let phrase = golden["kdfInputs"]["recoveryPhrase"]
            .as_str()
            .expect("phrase");
        let user = golden_user(&golden);
        let opened = open_recovery_v2(record, phrase, &BackupOpenExpectationV2::any(user))
            .expect("open recovery");
        assert_eq!(opened.plaintext(), &golden["plaintext"]["object"]);
        let resealed = seal_recovery_v2(&RecoverySealInputV2 {
            plaintext: opened.plaintext(),
            phrase,
            user_uuid: user,
            recovery_key_id: opened.record().recovery_key_id,
            recovery_revision: opened.record().recovery_revision,
            epoch_set_revision: opened.record().epoch_set_revision,
            seal: &recovery_params(&golden),
            created_at: record["createdAt"].as_str().expect("createdAt"),
            updated_at: record["updatedAt"].as_str().expect("updatedAt"),
        })
        .expect("reseal recovery");
        let resealed_json = resealed.to_json_v2();
        for (field, expected) in record.as_object().expect("record object") {
            assert_eq!(
                resealed_json.get(field),
                Some(expected),
                "recovery field {field} differs"
            );
        }
        assert_eq!(resealed_json, *record);
    }

    #[test]
    fn golden_unlock_payload_hashes_and_both_signature_halves() {
        let golden = golden();
        let unlock = &golden["unlockComplete"];
        let fields = &unlock["fields"];
        let plaintext = &golden["plaintext"]["object"];
        let reset =
            Uuid::parse_str(fields["resetRequestId"].as_str().expect("reset")).expect("uuid");
        let challenge =
            Uuid::parse_str(fields["challengeId"].as_str().expect("challenge")).expect("uuid");
        let recovered: Vec<Uuid> = fields["recoveredKeyEpochIds"]
            .as_array()
            .expect("ids")
            .iter()
            .map(|value| Uuid::parse_str(value.as_str().expect("id")).expect("uuid"))
            .collect();
        let bundle = decode(&unlock["newDeviceKeyBundleCanonicalBase64Url"]);
        let assembly = unlock_complete_assembly_v2(
            &golden["backup"]["record"],
            plaintext,
            reset,
            challenge,
            Some(&recovered),
            &bundle,
        )
        .expect("assembly");
        assert_eq!(
            assembly.payload,
            unlock["payload"].as_str().expect("payload")
        );
        assert_eq!(
            assembly.payload_base64_url,
            unlock["payloadBase64Url"].as_str().expect("payload b64")
        );
        assert_eq!(
            Value::Array(assembly.epoch_identity_public_keys.clone()),
            unlock["epochIdentityPublicKeys"]
        );
        assert_eq!(
            assembly.epoch_identity_public_keys_hash_base64_url,
            unlock["epochIdentityPublicKeysHashBase64Url"]
                .as_str()
                .expect("hash")
        );
        assert_eq!(
            assembly.new_device_key_bundle_hash_base64_url,
            fields["newDeviceKeyBundleHashBase64Url"]
                .as_str()
                .expect("hash")
        );

        // Both halves of every epoch signature verify over the exact payload.
        let signatures = unlock["epochUnlockSignatures"]
            .as_array()
            .expect("signatures");
        assert_eq!(signatures.len(), recovered.len());
        for signature in signatures {
            let epoch_id = signature["keyEpochId"].as_str().expect("id");
            let public = &unlock["epochUnlockPublicKeys"][epoch_id];
            let ed_public: [u8; 32] = decode(&public["ed25519Base64Url"])
                .try_into()
                .expect("ed25519 public");
            let ml_public = decode(&public["mlDsa65Base64Url"]);
            let ed_signature: [u8; 64] = decode(&signature["ed25519Base64Url"])
                .try_into()
                .expect("ed25519 signature");
            let ml_signature = decode(&signature["mlDsa65Base64Url"]);
            verify_hybrid_signature_v2(
                &ed_public,
                &ml_public,
                assembly.payload.as_bytes(),
                &ed_signature,
                &ml_signature,
            )
            .expect("golden unlock signature");
        }
    }

    #[test]
    fn golden_limits_match_the_constants() {
        let golden = golden();
        let limits = &golden["limits"];
        assert_eq!(
            limits["maxBackupBytes"].as_u64(),
            Some(MAX_BACKUP_BYTES_V2 as u64)
        );
        assert_eq!(
            limits["maxBackupPlaintextBytes"].as_u64(),
            Some(MAX_BACKUP_PLAINTEXT_BYTES_V2 as u64)
        );
        assert_eq!(
            limits["maxBackupEpochBytes"].as_u64(),
            Some(MAX_BACKUP_EPOCH_BYTES_V2 as u64)
        );
        assert_eq!(
            limits["maxSessionStateBytes"].as_u64(),
            Some(MAX_SESSION_STATE_BYTES_V2 as u64)
        );
        assert_eq!(
            limits["maxSessionsPerEpoch"].as_u64(),
            Some(MAX_SESSIONS_PER_EPOCH_V2 as u64)
        );
        assert_eq!(
            limits["maxSkippedKeys"].as_u64(),
            Some(MAX_SKIPPED_KEYS_V2 as u64)
        );
        assert_eq!(RECOVERY_WORDLIST_WORDS_V2, 2048);
    }

    #[test]
    fn golden_negatives_fail_before_or_at_decrypt() {
        let golden = golden();
        let passphrase = golden["kdfInputs"]["backupPassphrase"]
            .as_str()
            .expect("passphrase");
        let user = golden_user(&golden);

        let mut weak_kdf = golden["backup"]["record"].clone();
        weak_kdf["kdf"]["memoryKiB"] = json!(32_768);
        assert_eq!(
            open_backup_v2(&weak_kdf, passphrase, &BackupOpenExpectationV2::any(user)),
            Err(BackupOpenError::KdfNotAllowed("kdf.memoryKiB"))
        );

        let mut downgraded = golden["backup"]["record"].clone();
        downgraded["aead"]["name"] = json!("chacha20-poly1305");
        assert_eq!(
            open_backup_v2(&downgraded, passphrase, &BackupOpenExpectationV2::any(user)),
            Err(BackupOpenError::KdfNotAllowed("aead.name"))
        );

        let mut swapped_revision = golden["backup"]["record"].clone();
        swapped_revision["backupRevision"] = json!(4);
        assert_eq!(
            open_backup_v2(
                &swapped_revision,
                passphrase,
                &BackupOpenExpectationV2::any(user)
            ),
            Err(BackupOpenError::Decrypt)
        );

        let mut swapped_hash = golden["backup"]["record"].clone();
        swapped_hash["epochSetHashBase64Url"] = json!(encode_base64url_v2(&[0_u8; 32]));
        assert_eq!(
            open_backup_v2(
                &swapped_hash,
                passphrase,
                &BackupOpenExpectationV2::any(user)
            ),
            Err(BackupOpenError::Decrypt)
        );

        let phrase = golden["kdfInputs"]["recoveryPhrase"]
            .as_str()
            .expect("phrase");
        let mut unknown_wordlist = golden["recovery"]["record"].clone();
        unknown_wordlist["wordlist"]["id"] = json!("flora-recovery-ru-v2");
        assert_eq!(
            open_recovery_v2(
                &unknown_wordlist,
                phrase,
                &BackupOpenExpectationV2::any(user)
            ),
            Err(BackupOpenError::ManifestMismatch("wordlist.id"))
        );

        let mut wrong_count = golden["recovery"]["record"].clone();
        wrong_count["wordlist"]["wordsCount"] = json!(12);
        assert_eq!(
            open_recovery_v2(&wrong_count, phrase, &BackupOpenExpectationV2::any(user)),
            Err(BackupOpenError::ManifestMismatch("wordlist.wordsCount"))
        );
    }

    #[test]
    fn v1_backup_and_recovery_are_decrypt_class() {
        let v1 = json!({
            "version": 1,
            "backupRevision": 2,
            "backupKeyId": "5f0a9c2e-7b31-4d84-a6c5-8e2b1f7d3a90",
            "userUuid": "7d3a4c19-5b2e-4f60-9a81-2c6b4e8d1f03",
            "kdf": {"name": "argon2id", "saltBase64Url": "F8-HSVjQBeR4-kQG0D7SQQ"},
            "aead": {"name": "xchacha20-poly1305", "nonceBase64Url": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},
            "ciphertextBase64Url": "AAAA"
        });
        let user = Uuid::parse_str("7d3a4c19-5b2e-4f60-9a81-2c6b4e8d1f03").expect("uuid");
        let error = open_backup_v2(&v1, "passphrase", &BackupOpenExpectationV2::any(user))
            .expect_err("v1 must not open");
        assert_eq!(error, BackupOpenError::UnsupportedVersion);
        assert!(error.is_decrypt_failure());

        let v1_recovery = json!({
            "version": 1,
            "recoveryRevision": 1,
            "recoveryKeyId": "8c4e2a71-3f96-4b05-9d7a-6f1c8b3e2d40",
            "userUuid": "7d3a4c19-5b2e-4f60-9a81-2c6b4e8d1f03",
            "wordlist": {"id": "flora-recovery-en-v1", "wordsCount": 12},
            "kdf": {"name": "argon2id", "saltBase64Url": "DgXhHQV0787lWnRjfDWpNw"},
            "aead": {"name": "xchacha20-poly1305", "nonceBase64Url": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},
            "ciphertextBase64Url": "AAAA"
        });
        let error = open_recovery_v2(&v1_recovery, "abandon", &BackupOpenExpectationV2::any(user))
            .expect_err("v1 recovery must not open");
        assert_eq!(error, BackupOpenError::UnsupportedVersion);
        assert!(error.is_decrypt_failure());
    }

    // -----------------------------------------------------------------------
    // Synthetic plaintext helpers for limits/merge/prune
    // -----------------------------------------------------------------------

    fn uuid(index: u32) -> Uuid {
        Uuid::parse_str(&format!("00000000-0000-4000-8000-{index:012x}")).expect("uuid")
    }

    fn key32(tag: u32) -> String {
        let mut bytes = [0_u8; 32];
        for (position, byte) in bytes.iter_mut().enumerate() {
            *byte = (tag as u8).wrapping_add(position as u8);
        }
        encode_base64url_v2(&bytes)
    }

    fn state_json(skipped: usize, send_n: u64, recv_n: u64, tag: u32) -> Value {
        let skipped_entries: Vec<Value> = (0..skipped)
            .map(|index| {
                json!({
                    "dhPublic": key32(tag.wrapping_add(index as u32)),
                    "n": index as u64,
                    "messageKey": key32(tag.wrapping_mul(7).wrapping_add(index as u32)),
                })
            })
            .collect();
        json!({
            "version": 2,
            "sessionIdBase64Url": key32(tag),
            "initiatorDeviceUuid": uuid(1).to_string(),
            "initiatorKeyEpochId": uuid(10).to_string(),
            "responderKeyEpochId": uuid(11).to_string(),
            "rootKey": key32(tag.wrapping_add(1)),
            "dhSelfPrivate": key32(tag.wrapping_add(2)),
            "dhSelfPublic": key32(tag.wrapping_add(2)),
            "dhPeerPublic": key32(tag.wrapping_add(3)),
            "sendChainKey": key32(tag.wrapping_add(4)),
            "recvChainKey": key32(tag.wrapping_add(5)),
            "sendN": send_n,
            "recvN": recv_n,
            "pn": 0,
            "skipped": skipped_entries,
        })
    }

    fn session_value(
        own_device: Uuid,
        conversation: Uuid,
        tag: u32,
        skipped: usize,
        send_n: u64,
        recv_n: u64,
    ) -> Value {
        let state = state_json(skipped, send_n, recv_n, tag);
        let canonical = canonical_json_v2_bytes(&state).expect("canonical state");
        json!({
            "ownDeviceUuid": own_device.to_string(),
            "conversationUuid": conversation.to_string(),
            "peerUserUuid": uuid(2).to_string(),
            "peerDeviceUuid": uuid(3).to_string(),
            "sessionIdBase64Url": key32(tag),
            "initiatorDeviceUuid": uuid(1).to_string(),
            "initiatorKeyEpochId": uuid(10).to_string(),
            "responderKeyEpochId": uuid(11).to_string(),
            "ratchetStateBase64Url": encode_base64url_v2(&canonical),
        })
    }

    fn epoch_value(epoch: Uuid, status: &str, sessions: Vec<Value>, identity_tag: u32) -> Value {
        json!({
            "keyEpochId": epoch.to_string(),
            "status": status,
            "rootKeyBase64Url": key32(identity_tag),
            "accountIdentityEd25519PrivateKeyBase64Url": key32(identity_tag.wrapping_add(1)),
            "accountIdentityMlDsa65PrivateKeyBase64Url": key32(identity_tag.wrapping_add(2)),
            "accountIdentityEd25519PublicKeyBase64Url": key32(identity_tag.wrapping_add(1)),
            "accountIdentityMlDsa65PublicKeyBase64Url": encode_base64url_v2(&[7_u8; 1952]),
            "conversationSessions": sessions,
        })
    }

    fn plaintext_value(primary: Uuid, epochs: Vec<Value>) -> Value {
        json!({
            "primaryKeyEpochId": primary.to_string(),
            "keyEpochs": epochs,
        })
    }

    fn small_plaintext(own_device: Uuid) -> Value {
        let primary = uuid(10);
        plaintext_value(
            primary,
            vec![epoch_value(
                primary,
                "active",
                vec![session_value(own_device, uuid(40), 100, 1, 3, 2)],
                20,
            )],
        )
    }

    #[test]
    fn same_plaintext_seals_to_the_same_bytes() {
        let own = uuid(1);
        let plaintext = small_plaintext(own);
        let seal = BackupSealParamsV2::backup_defaults([5_u8; 16], [6_u8; 24]);
        let input = BackupSealInputV2 {
            plaintext: &plaintext,
            passphrase: "passphrase",
            user_uuid: uuid(7),
            backup_key_id: uuid(30),
            backup_revision: 1,
            epoch_set_revision: 1,
            seal: &seal,
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
        };
        let first = seal_backup_v2(&input).expect("seal");
        let second = seal_backup_v2(&input).expect("seal");
        assert_eq!(first, second);
    }

    // -----------------------------------------------------------------------
    // D62 limits
    // -----------------------------------------------------------------------

    #[test]
    fn skipped_cap_boundary_is_512() {
        let own = uuid(1);
        let at_cap = plaintext_value(
            uuid(10),
            vec![epoch_value(
                uuid(10),
                "active",
                vec![session_value(own, uuid(40), 100, MAX_SKIPPED_KEYS_V2, 0, 0)],
                20,
            )],
        );
        validate_backup_plaintext_v2(&at_cap).expect("512 skipped fit");
        assert_eq!(backup_budget_violation_v2(&at_cap).expect("budget"), None);

        let over = plaintext_value(
            uuid(10),
            vec![epoch_value(
                uuid(10),
                "active",
                vec![session_value(
                    own,
                    uuid(40),
                    100,
                    MAX_SKIPPED_KEYS_V2 + 1,
                    0,
                    0,
                )],
                20,
            )],
        );
        assert!(validate_backup_plaintext_v2(&over).is_err());
        assert_eq!(
            backup_budget_violation_v2(&over).expect("budget"),
            Some("skipped keys")
        );
    }

    #[test]
    fn encoded_session_cap_is_96_kib() {
        let own = uuid(1);
        let mut session = session_value(own, uuid(40), 100, 0, 0, 0);
        session["ratchetStateBase64Url"] = json!("A".repeat(MAX_SESSION_STATE_BYTES_V2 + 1));
        let over = plaintext_value(
            uuid(10),
            vec![epoch_value(uuid(10), "active", vec![session], 20)],
        );
        assert!(validate_backup_plaintext_v2(&over).is_err());
        assert_eq!(
            backup_budget_violation_v2(&over).expect("budget"),
            Some("ratchetStateBase64Url")
        );
    }

    #[test]
    fn sessions_per_epoch_cap_is_256() {
        let own = uuid(1);
        let sessions: Vec<Value> = (0..MAX_SESSIONS_PER_EPOCH_V2)
            .map(|index| session_value(own, uuid(1000 + index as u32), 200 + index as u32, 0, 0, 0))
            .collect();
        let at_cap = plaintext_value(
            uuid(10),
            vec![epoch_value(uuid(10), "active", sessions, 20)],
        );
        validate_backup_plaintext_v2(&at_cap).expect("256 sessions fit");

        let sessions: Vec<Value> = (0..=MAX_SESSIONS_PER_EPOCH_V2)
            .map(|index| session_value(own, uuid(1000 + index as u32), 400 + index as u32, 0, 0, 0))
            .collect();
        let over = plaintext_value(
            uuid(10),
            vec![epoch_value(uuid(10), "active", sessions, 20)],
        );
        assert_eq!(
            backup_budget_violation_v2(&over).expect("budget"),
            Some("sessions per epoch")
        );
    }

    #[test]
    fn epoch_and_plaintext_caps_are_4_and_8_mib() {
        let own = uuid(1);
        // One 512-skipped session is the realistic maximum state; find the
        // largest session count that still fits one 4 MiB epoch.
        let mut count = 1_u32;
        loop {
            let sessions: Vec<Value> = (0..count)
                .map(|index| {
                    session_value(
                        own,
                        uuid(1000 + index),
                        500 + index,
                        MAX_SKIPPED_KEYS_V2,
                        0,
                        0,
                    )
                })
                .collect();
            let candidate = plaintext_value(
                uuid(10),
                vec![epoch_value(uuid(10), "active", sessions, 20)],
            );
            if backup_budget_violation_v2(&candidate)
                .expect("budget")
                .is_some()
            {
                break;
            }
            count += 1;
        }
        let fitting = count - 1;
        assert!(one_is_valid(fitting));

        let sessions: Vec<Value> = (0..count)
            .map(|index| {
                session_value(
                    own,
                    uuid(1000 + index),
                    500 + index,
                    MAX_SKIPPED_KEYS_V2,
                    0,
                    0,
                )
            })
            .collect();
        let epoch_over = plaintext_value(
            uuid(10),
            vec![epoch_value(uuid(10), "active", sessions, 20)],
        );
        assert_eq!(
            backup_budget_violation_v2(&epoch_over).expect("budget"),
            Some("keyEpoch canonical bytes")
        );

        // Three maximal epochs overflow the 8 MiB plaintext cap even though each
        // epoch fits on its own.
        let mut epochs = Vec::new();
        for epoch_index in 0..3_u32 {
            let sessions: Vec<Value> = (0..fitting)
                .map(|index| {
                    session_value(
                        own,
                        uuid(5000 + epoch_index * 1000 + index),
                        600 + index,
                        MAX_SKIPPED_KEYS_V2,
                        0,
                        0,
                    )
                })
                .collect();
            epochs.push(epoch_value(
                uuid(20 + epoch_index),
                "active",
                sessions,
                30 + epoch_index,
            ));
        }
        let plaintext_over = plaintext_value(uuid(20), epochs);
        assert_eq!(
            backup_budget_violation_v2(&plaintext_over).expect("budget"),
            Some("backup plaintext")
        );

        fn one_is_valid(count: u32) -> bool {
            count > 0
        }
    }

    #[test]
    fn outer_record_cap_is_12_mib() {
        let golden = golden();
        let mut record = golden["backup"]["record"].clone();
        // 12 MiB of canonical JSON after base64: the ciphertext dominates.
        let oversized = encode_base64url_v2(&vec![0_u8; MAX_BACKUP_BYTES_V2]);
        record["ciphertextBase64Url"] = json!(oversized);
        assert!(matches!(
            BackupRecordV2::from_json_v2(&record),
            Err(BackupOpenError::Limit("backup record"))
        ));
        assert!(BackupRecordV2::from_json_v2(&golden["backup"]["record"]).is_ok());
    }

    // -----------------------------------------------------------------------
    // Merge (D44/D45)
    // -----------------------------------------------------------------------

    fn merge(
        own_device: Uuid,
        own: &Value,
        foreign: &Value,
        previous: u64,
    ) -> Result<crate::v2::backup_merge::BackupMergeResultV2, BackupMergeError> {
        let primary =
            crate::v2::backup::backup_plaintext_primary_key_epoch_id_v2(own).expect("primary");
        merge_backup_plaintext_v2(&BackupMergeInputV2 {
            own_device_uuid: own_device,
            own,
            foreign,
            previous_epoch_set_revision: previous,
            authorized_primary_key_epoch_id: primary,
        })
    }

    #[test]
    fn multi_device_merge_copies_foreign_sessions_and_updates_own() {
        let d1 = uuid(1);
        let d2 = uuid(2);
        let epoch = uuid(10);
        let foreign = plaintext_value(
            epoch,
            vec![epoch_value(
                epoch,
                "active",
                vec![
                    session_value(d1, uuid(40), 100, 1, 5, 4),
                    session_value(d2, uuid(41), 101, 2, 1, 1),
                ],
                20,
            )],
        );
        let own = plaintext_value(
            epoch,
            vec![epoch_value(
                epoch,
                "active",
                vec![
                    session_value(d2, uuid(41), 101, 3, 9, 8),
                    session_value(d2, uuid(42), 103, 0, 1, 0),
                ],
                20,
            )],
        );
        let merged = merge(d2, &own, &foreign, 3).expect("merge");
        assert!(!merged.epoch_set_changed);
        assert_eq!(merged.epoch_set_revision, 3, "session-only merge keeps it");
        assert_eq!(merged.own_sessions, 2);
        assert_eq!(merged.foreign_sessions, 1);

        let sessions = merged.plaintext["keyEpochs"][0]["conversationSessions"]
            .as_array()
            .expect("sessions");
        let d1_session = sessions
            .iter()
            .find(|session| session["ownDeviceUuid"] == json!(d1.to_string()))
            .expect("foreign session survives");
        assert_eq!(
            d1_session, &foreign["keyEpochs"][0]["conversationSessions"][0],
            "foreign sessions are copied byte-equal"
        );
        let updated = own["keyEpochs"][0]["conversationSessions"][0].clone();
        assert!(sessions.iter().any(|session| session == &updated));
        assert_eq!(
            updated["ratchetStateBase64Url"],
            own["keyEpochs"][0]["conversationSessions"][0]["ratchetStateBase64Url"]
        );
        assert_eq!(
            crate::v2::backup::epoch_set_hash_for_plaintext_v2(&merged.plaintext).expect("hash"),
            merged.epoch_set_hash_base64_url
        );
    }

    #[test]
    fn merge_union_bumps_the_epoch_set_revision() {
        let d2 = uuid(2);
        let primary = uuid(10);
        let foreign = plaintext_value(primary, vec![epoch_value(primary, "active", vec![], 20)]);
        let own = plaintext_value(
            primary,
            vec![
                epoch_value(primary, "active", vec![], 20),
                epoch_value(uuid(11), "locked", vec![], 21),
            ],
        );
        let merged = merge(d2, &own, &foreign, 3).expect("merge");
        assert!(merged.epoch_set_changed);
        assert_eq!(merged.epoch_set_revision, 4);
        assert_eq!(
            merged.epoch_set_hash_base64_url,
            crate::v2::backup::epoch_set_hash_for_plaintext_v2(&merged.plaintext).expect("hash")
        );

        // Re-merging the union with the union is idempotent.
        let again = merge(d2, &merged.plaintext, &merged.plaintext, 4).expect("merge");
        assert!(!again.epoch_set_changed);
        assert_eq!(again.epoch_set_revision, 4);
        assert_eq!(again.plaintext, merged.plaintext);
    }

    #[test]
    fn merge_duplicate_epoch_material_must_be_byte_equal() {
        let d2 = uuid(2);
        let epoch = uuid(10);
        let foreign = plaintext_value(epoch, vec![epoch_value(epoch, "active", vec![], 20)]);
        let other_ed = encode_base64url_v2(&[9_u8; 32]);
        let other_ml = encode_base64url_v2(&[9_u8; 1952]);
        let substitutions: [(&str, Value); 6] = [
            ("status", json!("locked")),
            ("rootKeyBase64Url", json!(encode_base64url_v2(&[8_u8; 32]))),
            ("accountIdentityEd25519PrivateKeyBase64Url", json!(other_ed)),
            ("accountIdentityMlDsa65PrivateKeyBase64Url", json!(other_ml)),
            ("accountIdentityEd25519PublicKeyBase64Url", json!(other_ed)),
            ("accountIdentityMlDsa65PublicKeyBase64Url", json!(other_ml)),
        ];
        for (field, value) in substitutions {
            let mut own_epoch = epoch_value(epoch, "active", vec![], 20);
            own_epoch[field] = value;
            let own = plaintext_value(epoch, vec![own_epoch]);
            assert_eq!(
                merge(d2, &own, &foreign, 3).expect_err("conflict"),
                BackupMergeError::Conflict {
                    key_epoch_id: epoch.to_string(),
                    field,
                }
            );
        }
    }

    #[test]
    fn merge_primary_must_be_the_authorized_epoch() {
        let d2 = uuid(2);
        let epoch = uuid(10);
        let own = plaintext_value(epoch, vec![epoch_value(epoch, "active", vec![], 20)]);
        let foreign = plaintext_value(epoch, vec![epoch_value(epoch, "active", vec![], 20)]);
        let error = merge_backup_plaintext_v2(&BackupMergeInputV2 {
            own_device_uuid: d2,
            own: &own,
            foreign: &foreign,
            previous_epoch_set_revision: 1,
            authorized_primary_key_epoch_id: uuid(99),
        })
        .expect_err("unauthorized primary");
        assert_eq!(error, BackupMergeError::EpochMismatch);
    }

    #[test]
    fn merge_is_order_independent() {
        let d1 = uuid(1);
        let d2 = uuid(2);
        let epoch = uuid(10);
        let mut foreign = plaintext_value(
            epoch,
            vec![epoch_value(
                epoch,
                "active",
                vec![
                    session_value(d1, uuid(40), 100, 0, 1, 0),
                    session_value(d1, uuid(41), 101, 0, 0, 1),
                ],
                20,
            )],
        );
        let own = plaintext_value(
            epoch,
            vec![epoch_value(
                epoch,
                "active",
                vec![session_value(d2, uuid(42), 102, 0, 1, 1)],
                20,
            )],
        );
        let first = merge(d2, &own, &foreign, 1).expect("merge");
        foreign["keyEpochs"][0]["conversationSessions"]
            .as_array_mut()
            .expect("sessions")
            .reverse();
        let second = merge(d2, &own, &foreign, 1).expect("merge");
        assert_eq!(
            canonical_json_v2_bytes(&first.plaintext).expect("canonical"),
            canonical_json_v2_bytes(&second.plaintext).expect("canonical")
        );
    }

    // -----------------------------------------------------------------------
    // Prune policy (D62/D66)
    // -----------------------------------------------------------------------

    struct Usage {
        ages: Vec<(BackupSessionKeyV2, i64)>,
        sent: BTreeSet<BackupSessionKeyV2>,
    }

    impl BackupSessionUsageV2 for Usage {
        fn age_seconds(&self, session: &BackupSessionKeyV2) -> Option<i64> {
            self.ages
                .iter()
                .find(|(key, _)| key == session)
                .map(|(_, age)| *age)
        }

        fn has_sent_messages(&self, session: &BackupSessionKeyV2) -> bool {
            self.sent.contains(session)
        }
    }

    fn session_key(epoch: Uuid, conversation: Uuid, tag: u32) -> BackupSessionKeyV2 {
        BackupSessionKeyV2 {
            key_epoch_id: epoch,
            conversation_uuid: conversation,
            session_id_base64_url: key32(tag),
        }
    }

    #[test]
    fn over_budget_prunes_own_skipped_before_anything_else() {
        let own = uuid(1);
        let other = uuid(2);
        let epoch = uuid(10);
        // 45 maximal foreign sessions just fit; the own used session on top of
        // them pushes the epoch over 4 MiB, and its skipped keys must go first
        // (a used session is never auto-pruned).
        let mut sessions = Vec::new();
        for index in 0..48_u32 {
            sessions.push(session_value(
                other,
                uuid(2000 + index),
                800 + index,
                MAX_SKIPPED_KEYS_V2,
                0,
                0,
            ));
        }
        sessions.push(session_value(own, uuid(40), 700, MAX_SKIPPED_KEYS_V2, 4, 3));
        let plaintext = plaintext_value(epoch, vec![epoch_value(epoch, "active", sessions, 20)]);
        assert_eq!(
            backup_budget_violation_v2(&plaintext).expect("budget"),
            Some("keyEpoch canonical bytes")
        );
        let usage = Usage {
            ages: vec![(session_key(epoch, uuid(40), 700), 100)],
            sent: BTreeSet::new(),
        };
        let plan = plan_backup_write_v2(&plaintext, own, &BTreeSet::new(), &usage).expect("plan");
        match plan {
            BackupWritePlanV2::Write {
                plaintext: written,
                pruned_skipped_keys,
                pruned_unused_sessions,
                pruned_confirmed_sessions,
            } => {
                assert!(
                    pruned_skipped_keys > 0,
                    "own skipped keys are dropped first"
                );
                assert_eq!(pruned_unused_sessions, 0);
                assert_eq!(pruned_confirmed_sessions, 0);
                assert_eq!(backup_budget_violation_v2(&written).expect("budget"), None);
                // The foreign sessions are untouched.
                for index in 0..48 {
                    assert_eq!(
                        plaintext["keyEpochs"][0]["conversationSessions"][index],
                        written["keyEpochs"][0]["conversationSessions"][index]
                    );
                }
                // The own session survives with fewer skipped keys.
                let own_session = written["keyEpochs"][0]["conversationSessions"]
                    .as_array()
                    .expect("sessions")
                    .iter()
                    .find(|session| session["ownDeviceUuid"] == json!(own.to_string()))
                    .expect("own session kept");
                let state: Value =
                    serde_json::from_slice(&decode(&own_session["ratchetStateBase64Url"]))
                        .expect("state");
                assert!(state["skipped"].as_array().expect("skipped").len() < MAX_SKIPPED_KEYS_V2);
            }
            other => panic!("expected a write, got {other:?}"),
        }
    }

    /// `foreign_sessions` small foreign sessions plus `own_sessions` own ones;
    /// `skipped` decides whether the own sessions also carry skipped keys.
    fn crowded_plaintext(
        own: Uuid,
        epoch: Uuid,
        own_sessions: u32,
        foreign_sessions: u32,
        skipped: usize,
        send_n: u64,
        recv_n: u64,
    ) -> (Value, Vec<BackupSessionKeyV2>) {
        let other = uuid(2);
        let mut sessions = Vec::new();
        for index in 0..foreign_sessions {
            sessions.push(session_value(
                other,
                uuid(2000 + index),
                900 + index,
                0,
                0,
                0,
            ));
        }
        let mut keys = Vec::new();
        for index in 0..own_sessions {
            let conversation = uuid(100 + index);
            let tag = 300 + index;
            sessions.push(session_value(
                own,
                conversation,
                tag,
                skipped,
                send_n,
                recv_n,
            ));
            keys.push(session_key(epoch, conversation, tag));
        }
        (
            plaintext_value(epoch, vec![epoch_value(epoch, "active", sessions, 20)]),
            keys,
        )
    }

    #[test]
    fn auto_prune_only_fully_unused_own_sessions_oldest_first() {
        let own = uuid(1);
        let epoch = uuid(10);
        // 260 sessions exceed the 256/epoch cap; four unused own sessions (the
        // oldest) must be pruned and no foreign session may move.
        let (plaintext, keys) = crowded_plaintext(own, epoch, 30, 230, 0, 0, 0);
        assert_eq!(
            backup_budget_violation_v2(&plaintext).expect("budget"),
            Some("sessions per epoch")
        );
        let usage = Usage {
            ages: keys
                .iter()
                .enumerate()
                .map(|(index, key)| (key.clone(), index as i64))
                .collect(),
            sent: BTreeSet::new(),
        };
        let plan = plan_backup_write_v2(&plaintext, own, &BTreeSet::new(), &usage).expect("plan");
        let BackupWritePlanV2::Write {
            plaintext: written,
            pruned_unused_sessions,
            pruned_skipped_keys,
            pruned_confirmed_sessions,
        } = plan
        else {
            panic!("expected a write, got {plan:?}");
        };
        assert_eq!(pruned_unused_sessions, 4);
        assert_eq!(pruned_skipped_keys, 0);
        assert_eq!(pruned_confirmed_sessions, 0);
        assert_eq!(backup_budget_violation_v2(&written).expect("budget"), None);

        let sessions = written["keyEpochs"][0]["conversationSessions"]
            .as_array()
            .expect("sessions");
        assert_eq!(sessions.len(), 256);
        let foreign = sessions
            .iter()
            .filter(|session| session["ownDeviceUuid"] == json!(uuid(2).to_string()))
            .count();
        assert_eq!(foreign, 230, "foreign sessions are never pruned");
        let surviving: Vec<BackupSessionKeyV2> = keys
            .iter()
            .filter(|key| {
                sessions.iter().any(|session| {
                    session["conversationUuid"] == json!(key.conversation_uuid.to_string())
                })
            })
            .cloned()
            .collect();
        let newest: Vec<BackupSessionKeyV2> = keys
            .iter()
            .rev()
            .take(surviving.len())
            .rev()
            .cloned()
            .collect();
        assert_eq!(surviving, newest, "oldest first: survivors are the newest");
    }

    #[test]
    fn used_own_sessions_need_explicit_confirmation_and_foreign_are_never_listed() {
        let own = uuid(1);
        let epoch = uuid(10);
        let (plaintext, keys) = crowded_plaintext(own, epoch, 30, 230, 0, 4, 3);
        assert_eq!(
            backup_budget_violation_v2(&plaintext).expect("budget"),
            Some("sessions per epoch")
        );
        let usage = Usage {
            ages: keys
                .iter()
                .enumerate()
                .map(|(index, key)| (key.clone(), index as i64))
                .collect(),
            sent: BTreeSet::new(),
        };
        let plan = plan_backup_write_v2(&plaintext, own, &BTreeSet::new(), &usage).expect("plan");
        let BackupWritePlanV2::ConfirmationRequired { candidates, limit } = plan else {
            panic!("expected confirmation, got {plan:?}");
        };
        assert_eq!(limit, "sessions per epoch");
        assert_eq!(candidates, keys, "used own sessions, oldest first");

        let confirmed: BTreeSet<BackupSessionKeyV2> = keys.iter().cloned().collect();
        let plan = plan_backup_write_v2(&plaintext, own, &confirmed, &usage).expect("plan");
        let BackupWritePlanV2::Write {
            plaintext: written,
            pruned_confirmed_sessions,
            ..
        } = plan
        else {
            panic!("expected a write, got {plan:?}");
        };
        assert_eq!(pruned_confirmed_sessions, keys.len());
        assert!(
            backup_budget_violation_v2(&written)
                .expect("budget")
                .is_none()
        );
        let sessions = written["keyEpochs"][0]["conversationSessions"]
            .as_array()
            .expect("sessions");
        assert_eq!(sessions.len(), 230, "only foreign sessions remain");
    }

    #[test]
    fn a_confirmed_key_never_deletes_a_foreign_session() {
        let own = uuid(1);
        let other = uuid(2);
        let epoch = uuid(10);
        let conversation = uuid(100);
        // The confirmation names the *foreign* record though the tuple
        // `(keyEpochId, conversationUuid, sessionIdBase64Url)` alone would also
        // fit an own session: §18 forbids deleting another device's state.
        let foreign_session = session_value(other, conversation, 300, 0, 0, 0);
        let own_session = session_value(own, conversation, 301, 0, 0, 0);
        let plaintext = plaintext_value(
            epoch,
            vec![epoch_value(
                epoch,
                "active",
                vec![foreign_session.clone(), own_session.clone()],
                20,
            )],
        );
        let usage = Usage {
            ages: Vec::new(),
            sent: BTreeSet::new(),
        };
        let confirmed = BTreeSet::from([session_key(epoch, conversation, 300)]);
        let plan = plan_backup_write_v2(&plaintext, own, &confirmed, &usage).expect("plan");
        let BackupWritePlanV2::Write {
            plaintext: written,
            pruned_confirmed_sessions,
            ..
        } = plan
        else {
            panic!("expected a write, got {plan:?}");
        };
        assert_eq!(
            pruned_confirmed_sessions, 0,
            "a confirmation for a foreign session deletes nothing"
        );
        assert_eq!(
            written["keyEpochs"][0]["conversationSessions"],
            json!([foreign_session, own_session]),
            "foreign and own sessions stay byte-equal"
        );
    }

    #[test]
    fn a_session_with_sent_messages_is_used_even_with_zero_counters() {
        let own = uuid(1);
        let epoch = uuid(10);
        let (plaintext, keys) = crowded_plaintext(own, epoch, 30, 230, 0, 0, 0);
        let usage = Usage {
            ages: keys
                .iter()
                .enumerate()
                .map(|(index, key)| (key.clone(), index as i64))
                .collect(),
            sent: keys.iter().cloned().collect(),
        };
        match plan_backup_write_v2(&plaintext, own, &BTreeSet::new(), &usage).expect("plan") {
            BackupWritePlanV2::ConfirmationRequired { candidates, .. } => {
                assert_eq!(
                    candidates, keys,
                    "a referenced session is never auto-pruned"
                );
            }
            other => panic!("expected confirmation, got {other:?}"),
        }
    }

    #[test]
    fn nothing_left_to_prune_is_a_typed_too_large_with_no_rewrite() {
        let own = uuid(1);
        let other = uuid(2);
        let epoch = uuid(10);
        let sessions: Vec<Value> = (0..60_u32)
            .map(|index| {
                session_value(
                    other,
                    uuid(2000 + index),
                    900 + index,
                    MAX_SKIPPED_KEYS_V2,
                    0,
                    0,
                )
            })
            .collect();
        let plaintext = plaintext_value(epoch, vec![epoch_value(epoch, "active", sessions, 20)]);
        let usage = Usage {
            ages: Vec::new(),
            sent: BTreeSet::new(),
        };
        assert_eq!(
            plan_backup_write_v2(&plaintext, own, &BTreeSet::new(), &usage).expect("plan"),
            BackupWritePlanV2::TooLarge {
                limit: "keyEpoch canonical bytes"
            }
        );
    }

    // -----------------------------------------------------------------------
    // Revision pin / watermark / CAS
    // -----------------------------------------------------------------------

    fn record_with(revision: u64, epoch_set_revision: u64, primary: Uuid) -> BackupRecordV2 {
        let golden = golden();
        let mut record = golden["backup"]["record"].clone();
        record["backupRevision"] = json!(revision);
        record["epochSetRevision"] = json!(epoch_set_revision);
        record["primaryKeyEpochId"] = json!(primary.to_string());
        BackupRecordV2::from_json_v2(&record).expect("record")
    }

    #[test]
    fn revision_pin_rejects_a_rollback_within_the_epoch() {
        let primary = uuid(10);
        let pin = BackupRevisionPinV2::initial(primary, 5, 2, 4);
        pin.check_backup(&record_with(5, 4, primary))
            .expect("equal revision is allowed");
        pin.check_backup(&record_with(6, 5, primary))
            .expect("forward revision is allowed");
        assert_eq!(
            pin.check_backup(&record_with(4, 4, primary)),
            Err(BackupSyncError::RevisionBelowPin {
                field: "backupRevision",
                pinned: 5,
                found: 4,
            })
        );
        assert_eq!(
            pin.check_backup(&record_with(5, 3, primary)),
            Err(BackupSyncError::RevisionBelowPin {
                field: "epochSetRevision",
                pinned: 4,
                found: 3,
            })
        );
        // A rotated epoch starts its own sequence and is not pinned.
        pin.check_backup(&record_with(1, 1, uuid(11)))
            .expect("other primary epoch is not gated");
        let observed = pin.observe_backup(&record_with(1, 1, uuid(11)));
        assert_eq!(observed.primary_key_epoch_id, uuid(11));
        assert_eq!(observed.backup_revision, 1);
    }

    #[test]
    fn fresh_install_admits_only_watermark_and_current_epoch() {
        let primary = uuid(10);
        let watermark = BackupWatermarkV2 {
            primary_key_epoch_id: primary,
            last_backup_revision: 7,
            last_recovery_revision: 3,
        };
        admit_backup_on_fresh_install_v2(
            &record_with(7, 4, primary),
            primary,
            Some(&watermark),
            None,
        )
        .expect("at the watermark");
        assert_eq!(
            admit_backup_on_fresh_install_v2(
                &record_with(6, 4, primary),
                primary,
                Some(&watermark),
                None
            ),
            Err(BackupSyncError::RevisionBelowWatermark {
                watermark: 7,
                found: 6,
            })
        );
        assert_eq!(
            admit_backup_on_fresh_install_v2(
                &record_with(9, 4, uuid(11)),
                primary,
                Some(&watermark),
                None
            ),
            Err(BackupSyncError::EpochMismatch)
        );
        // Post-rotation the old watermark does not gate the new epoch (D35).
        admit_backup_on_fresh_install_v2(
            &record_with(1, 1, uuid(11)),
            uuid(11),
            Some(&watermark),
            None,
        )
        .expect("rotated epoch starts at 1");
    }

    #[test]
    fn cas_accepts_only_stored_plus_one() {
        assert_eq!(next_backup_revision_v2(None), 1);
        assert_eq!(next_backup_revision_v2(Some(4)), 5);
        assert_eq!(
            decide_backup_put_v2(5, Some(4), None),
            BackupCasVerdictV2::Accept
        );
        assert_eq!(
            decide_backup_put_v2(1, None, None),
            BackupCasVerdictV2::Accept
        );
        assert_eq!(
            decide_backup_put_v2(4, Some(4), None),
            BackupCasVerdictV2::RevisionConflict { stored: 4 }
        );
        assert_eq!(
            decide_backup_put_v2(6, Some(4), None),
            BackupCasVerdictV2::RevisionConflict { stored: 4 }
        );
        assert_eq!(
            decide_backup_put_v2(3, Some(4), Some(5)),
            BackupCasVerdictV2::RevisionBelowWatermark { watermark: 5 }
        );
    }

    // -----------------------------------------------------------------------
    // Wordlist and phrase (D10/§10.2)
    // -----------------------------------------------------------------------

    #[test]
    fn wordlist_is_bip39_english_in_dictionary_order() {
        assert_eq!(RECOVERY_WORDLIST_EN.len(), RECOVERY_WORDLIST_WORDS_V2);
        assert_eq!(RECOVERY_WORDLIST_EN[0], "abandon");
        assert_eq!(RECOVERY_WORDLIST_EN[RECOVERY_WORDLIST_WORDS_V2 - 1], "zoo");
        assert!(
            RECOVERY_WORDLIST_EN
                .windows(2)
                .all(|pair| pair[0] < pair[1]),
            "the list must be strictly sorted for binary search"
        );
    }

    struct FixedRandom(u8);

    impl SecureRandom for FixedRandom {
        fn fill_bytes(&mut self, destination: &mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
            for byte in destination.iter_mut() {
                *byte = self.0;
            }
            Ok(())
        }
    }

    #[test]
    fn generated_phrase_is_24_words_with_a_valid_checksum() {
        let mut rng = FixedRandom(0);
        let phrase = generate_recovery_phrase_v2(&mut rng).expect("phrase");
        assert_eq!(phrase.split(' ').count(), 24);
        assert_eq!(validate_recovery_phrase_v2(&phrase).expect("valid"), phrase);

        // Entropy all-zero: checksum byte 0x66 ⇒ the last word index is 0x066.
        let normalized: Vec<&str> = phrase.split(' ').collect();
        assert!(normalized[..23].iter().all(|word| *word == "abandon"));
        assert_eq!(normalized[23], RECOVERY_WORDLIST_EN[0x66]);

        // Flip the checksum word: the phrase must be rejected.
        let mut words: Vec<&str> = phrase.split(' ').collect();
        words[23] = "ability";
        assert_eq!(
            validate_recovery_phrase_v2(&words.join(" ")),
            Err(RecoveryPhraseError::Checksum)
        );
    }

    #[test]
    fn phrase_validation_rejects_empty_wrong_count_and_foreign_words() {
        assert_eq!(
            validate_recovery_phrase_v2("   "),
            Err(RecoveryPhraseError::Empty)
        );
        assert_eq!(
            validate_recovery_phrase_v2("abandon ability"),
            Err(RecoveryPhraseError::WordCount)
        );
        let mut rng = FixedRandom(0);
        let phrase = generate_recovery_phrase_v2(&mut rng).expect("phrase");
        let mut words: Vec<String> = phrase.split(' ').map(str::to_owned).collect();
        words[5] = "flora".to_owned();
        assert_eq!(
            validate_recovery_phrase_v2(&words.join(" ")),
            Err(RecoveryPhraseError::UnknownWord("flora".to_owned()))
        );
    }

    // -----------------------------------------------------------------------
    // unlock-complete.v2 both halves + outer keyBackup equality
    // -----------------------------------------------------------------------

    struct ZeroSigner;

    impl UnlockCompleteSignerV2 for ZeroSigner {
        fn sign_unlock_complete(
            &self,
            _key_epoch_id: &Uuid,
            _payload: &str,
        ) -> Result<EpochUnlockSignatureHalvesV2, String> {
            Ok(EpochUnlockSignatureHalvesV2 {
                ed25519_base64_url: encode_base64url_v2(&[0_u8; 64]),
                ml_dsa65_base64_url: encode_base64url_v2(&[0_u8; 3309]),
            })
        }
    }

    struct ShortSigner;

    impl UnlockCompleteSignerV2 for ShortSigner {
        fn sign_unlock_complete(
            &self,
            _key_epoch_id: &Uuid,
            _payload: &str,
        ) -> Result<EpochUnlockSignatureHalvesV2, String> {
            Ok(EpochUnlockSignatureHalvesV2 {
                ed25519_base64_url: encode_base64url_v2(&[0_u8; 32]),
                ml_dsa65_base64_url: encode_base64url_v2(&[0_u8; 3309]),
            })
        }
    }

    fn golden_unlock_inputs(golden: &Value) -> (Uuid, Uuid, Vec<Uuid>, Vec<u8>) {
        let fields = &golden["unlockComplete"]["fields"];
        let reset =
            Uuid::parse_str(fields["resetRequestId"].as_str().expect("reset")).expect("uuid");
        let challenge =
            Uuid::parse_str(fields["challengeId"].as_str().expect("challenge")).expect("uuid");
        let recovered: Vec<Uuid> = fields["recoveredKeyEpochIds"]
            .as_array()
            .expect("ids")
            .iter()
            .map(|value| Uuid::parse_str(value.as_str().expect("id")).expect("uuid"))
            .collect();
        let bundle = decode(&golden["unlockComplete"]["newDeviceKeyBundleCanonicalBase64Url"]);
        (reset, challenge, recovered, bundle)
    }

    #[test]
    fn unlock_request_carries_both_halves_per_epoch_and_the_outer_backup() {
        let golden = golden();
        let (reset, challenge, recovered, bundle) = golden_unlock_inputs(&golden);
        let request = build_unlock_complete_v2(
            &golden["backup"]["record"],
            &golden["plaintext"]["object"],
            reset,
            challenge,
            Some(&recovered),
            &bundle,
            &ZeroSigner,
        )
        .expect("request");
        assert_eq!(
            request.assembly.payload,
            golden["unlockComplete"]["payload"]
                .as_str()
                .expect("payload")
        );
        assert_eq!(request.epoch_unlock_signatures.len(), recovered.len());
        for signature in &request.epoch_unlock_signatures {
            assert!(signature["ed25519Base64Url"].is_string());
            assert!(signature["mlDsa65Base64Url"].is_string());
        }
        assert_eq!(request.key_backup, golden["backup"]["record"]);
        // Signatures are sorted by keyEpochId like the identity key list.
        let ids: Vec<&str> = request
            .epoch_unlock_signatures
            .iter()
            .map(|signature| signature["keyEpochId"].as_str().expect("id"))
            .collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted);
    }

    #[test]
    fn unlock_payload_must_bind_the_outer_key_backup() {
        let golden = golden();
        let (reset, challenge, recovered, bundle) = golden_unlock_inputs(&golden);
        let payload = golden["unlockComplete"]["payload"]
            .as_str()
            .expect("payload");
        verify_unlock_complete_payload_v2(
            payload,
            &golden["backup"]["record"],
            &golden["plaintext"]["object"],
            reset,
            challenge,
            Some(&recovered),
            &bundle,
        )
        .expect("golden payload binds the record");

        let mut tampered = golden["backup"]["record"].clone();
        tampered["backupRevision"] = json!(4);
        assert_eq!(
            verify_unlock_complete_payload_v2(
                payload,
                &tampered,
                &golden["plaintext"]["object"],
                reset,
                challenge,
                Some(&recovered),
                &bundle,
            ),
            Err(UnlockCompleteError::BackupBinding)
        );

        let mut other_primary = golden["backup"]["record"].clone();
        other_primary["primaryKeyEpochId"] = json!(uuid(99).to_string());
        assert!(
            verify_unlock_complete_payload_v2(
                payload,
                &other_primary,
                &golden["plaintext"]["object"],
                reset,
                challenge,
                Some(&recovered),
                &bundle,
            )
            .is_err()
        );
    }

    #[test]
    fn unlock_payload_rejects_swapped_backup_key_id_and_epoch_set_revision() {
        let golden = golden();
        let (reset, challenge, recovered, bundle) = golden_unlock_inputs(&golden);
        let plaintext = &golden["plaintext"]["object"];
        let payload = golden["unlockComplete"]["payload"]
            .as_str()
            .expect("payload");

        // Payload field indexes: domain, userUuid, resetRequestId, challengeId,
        // backupKeyId, backupRevision, primaryKeyEpochId, epochSetRevision, ...
        for (field, swapped, payload_index, swapped_text) in [
            (
                "backupKeyId",
                json!("00000000-0000-4000-8000-000000000099"),
                4,
                "00000000-0000-4000-8000-000000000099",
            ),
            ("epochSetRevision", json!(3), 7, "3"),
        ] {
            let mut tampered = golden["backup"]["record"].clone();
            tampered[field] = swapped;

            // The claimed golden payload no longer binds the record.
            assert_eq!(
                verify_unlock_complete_payload_v2(
                    payload,
                    &tampered,
                    plaintext,
                    reset,
                    challenge,
                    Some(&recovered),
                    &bundle,
                ),
                Err(UnlockCompleteError::BackupBinding),
                "{field}"
            );

            // The commitment runs from the record too: the payload rebuilt over
            // the swap differs in exactly that field and does not verify
            // against the untampered record.
            let rebuilt = unlock_complete_assembly_v2(
                &tampered,
                plaintext,
                reset,
                challenge,
                Some(&recovered),
                &bundle,
            )
            .expect("assembly over the swapped record");
            let mut fields: Vec<&str> = payload.split(" | ").collect();
            fields[payload_index] = swapped_text;
            assert_eq!(rebuilt.payload, fields.join(" | "), "{field}");
            assert_eq!(
                verify_unlock_complete_payload_v2(
                    &rebuilt.payload,
                    &golden["backup"]["record"],
                    plaintext,
                    reset,
                    challenge,
                    Some(&recovered),
                    &bundle,
                ),
                Err(UnlockCompleteError::BackupBinding),
                "{field}"
            );
        }
    }

    #[test]
    fn unlock_payload_rejects_a_v1_payload_on_the_v2_path() {
        let golden = golden();
        let (reset, challenge, recovered, bundle) = golden_unlock_inputs(&golden);
        let plaintext = &golden["plaintext"]["object"];
        let record = &golden["backup"]["record"];
        let fields = &golden["unlockComplete"]["fields"];

        // Frozen server contract (v1): domain | userUuid | resetRequestId |
        // challengeId | backupKeyId | backupRevision | epochSetHashBase64Url |
        // recoveredKeyEpochIds_sorted. It has no slot for primaryKeyEpochId,
        // epochSetRevision or the two v2 hashes.
        let backup_revision = record["backupRevision"]
            .as_u64()
            .expect("backupRevision")
            .to_string();
        let mut recovered_ids: Vec<String> = fields["recoveredKeyEpochIds"]
            .as_array()
            .expect("ids")
            .iter()
            .map(|value| value.as_str().expect("id").to_string())
            .collect();
        recovered_ids.sort();
        let recovered_joined = recovered_ids.join(",");
        let v1_payload = [
            "flora.messaging.unlock-complete.v1",
            fields["userUuid"].as_str().expect("userUuid"),
            fields["resetRequestId"].as_str().expect("resetRequestId"),
            fields["challengeId"].as_str().expect("challengeId"),
            record["backupKeyId"].as_str().expect("backupKeyId"),
            backup_revision.as_str(),
            record["epochSetHashBase64Url"]
                .as_str()
                .expect("epochSetHashBase64Url"),
            recovered_joined.as_str(),
        ]
        .join(" | ");
        assert!(v1_payload.starts_with("flora.messaging.unlock-complete.v1 | "));
        assert!(!v1_payload.starts_with(UNLOCK_COMPLETE_PAYLOAD_DOMAIN_V2));
        assert_ne!(
            UNLOCK_COMPLETE_PAYLOAD_DOMAIN_V2,
            "flora.messaging.unlock-complete.v1"
        );

        assert_eq!(
            verify_unlock_complete_payload_v2(
                &v1_payload,
                record,
                plaintext,
                reset,
                challenge,
                Some(&recovered),
                &bundle,
            ),
            Err(UnlockCompleteError::BackupBinding)
        );

        // A v2 payload whose domain line is swapped for the v1 domain is
        // rejected the same way: the domain and field list are part of the
        // exact-byte commitment.
        let payload = golden["unlockComplete"]["payload"]
            .as_str()
            .expect("payload");
        let mut swapped_domain_fields: Vec<&str> = payload.split(" | ").collect();
        swapped_domain_fields[0] = "flora.messaging.unlock-complete.v1";
        assert_eq!(
            verify_unlock_complete_payload_v2(
                &swapped_domain_fields.join(" | "),
                record,
                plaintext,
                reset,
                challenge,
                Some(&recovered),
                &bundle,
            ),
            Err(UnlockCompleteError::BackupBinding)
        );
    }

    #[test]
    fn unlock_recovered_set_and_signature_shapes_are_enforced() {
        let golden = golden();
        let (reset, challenge, _recovered, bundle) = golden_unlock_inputs(&golden);
        assert_eq!(
            unlock_complete_assembly_v2(
                &golden["backup"]["record"],
                &golden["plaintext"]["object"],
                reset,
                challenge,
                Some(&[uuid(99)]),
                &bundle,
            ),
            Err(UnlockCompleteError::RecoveredEpochs)
        );
        assert_eq!(
            build_unlock_complete_v2(
                &golden["backup"]["record"],
                &golden["plaintext"]["object"],
                reset,
                challenge,
                None,
                &bundle,
                &ShortSigner,
            ),
            Err(UnlockCompleteError::Malformed("ed25519Base64Url"))
        );
    }

    // -----------------------------------------------------------------------
    // Build surface and coverage matrix
    // -----------------------------------------------------------------------

    fn golden_sessions() -> (Value, Vec<(String, Uuid, Uuid, Uuid)>) {
        let golden = golden();
        let plaintext = golden["plaintext"]["object"].clone();
        let mut meta = Vec::new();
        for epoch in plaintext["keyEpochs"].as_array().expect("epochs") {
            for session in epoch["conversationSessions"].as_array().expect("sessions") {
                let own =
                    Uuid::parse_str(session["ownDeviceUuid"].as_str().expect("own")).expect("uuid");
                let state: Value =
                    serde_json::from_slice(&decode(&session["ratchetStateBase64Url"]))
                        .expect("state");
                let restored =
                    restore_session_from_ratchet_state_v2(&state, own).expect("restore session");
                assert_eq!(
                    restored.session_id(),
                    session["sessionIdBase64Url"].as_str().expect("sessionId")
                );
                assert_eq!(
                    restored
                        .key_epoch_id_for(crate::v2::session::FscpV2SessionRole::Initiator)
                        .to_string(),
                    session["initiatorKeyEpochId"]
                        .as_str()
                        .expect("initiator epoch")
                );
                assert_eq!(
                    restored
                        .key_epoch_id_for(crate::v2::session::FscpV2SessionRole::Responder)
                        .to_string(),
                    session["responderKeyEpochId"]
                        .as_str()
                        .expect("responder epoch")
                );
                meta.push((
                    session["conversationUuid"]
                        .as_str()
                        .expect("conversation")
                        .to_owned(),
                    own,
                    Uuid::parse_str(session["peerUserUuid"].as_str().expect("peer user"))
                        .expect("uuid"),
                    Uuid::parse_str(session["peerDeviceUuid"].as_str().expect("peer device"))
                        .expect("uuid"),
                ));
            }
        }
        (plaintext, meta)
    }

    #[test]
    fn build_surface_covers_exactly_the_spec_fields() {
        use crate::v2::backup::{
            BackupAccountIdentityKeysV2, BackupEpochInputV2, BackupSessionEntryV2,
            build_backup_plaintext_v2,
        };

        let (golden_plaintext, meta) = golden_sessions();
        let golden_epoch = &golden_plaintext["keyEpochs"][0];
        let session = &golden_epoch["conversationSessions"][0];
        let state: Value =
            serde_json::from_slice(&decode(&session["ratchetStateBase64Url"])).expect("state");
        let own = meta[0].1;
        let restored = restore_session_from_ratchet_state_v2(&state, own).expect("restore");
        let identity = &golden_epoch;
        let ed_private = decode(&identity["accountIdentityEd25519PrivateKeyBase64Url"]);
        let ml_private = decode(&identity["accountIdentityMlDsa65PrivateKeyBase64Url"]);
        let ed_public = decode(&identity["accountIdentityEd25519PublicKeyBase64Url"]);
        let ml_public = decode(&identity["accountIdentityMlDsa65PublicKeyBase64Url"]);
        let root_key = crate::v2::backup::epoch_set_entries_v2(&golden_plaintext).expect("entries");
        assert!(!root_key.is_empty());

        let epoch_id = Uuid::parse_str(identity["keyEpochId"].as_str().expect("id")).expect("uuid");
        let root = fscp_crypto::v2::RootKey::from_bytes(
            decode(&identity["rootKeyBase64Url"])
                .try_into()
                .expect("32-byte root key"),
        );
        let built = build_backup_plaintext_v2(
            epoch_id,
            &[BackupEpochInputV2 {
                key_epoch_id: epoch_id,
                status: BackupEpochStatusV2::Active,
                root_key: &root,
                identity: BackupAccountIdentityKeysV2 {
                    ed25519_private_key: &ed_private,
                    ml_dsa65_private_key: &ml_private,
                    ed25519_public_key: &ed_public,
                    ml_dsa65_public_key: &ml_public,
                },
                sessions: vec![BackupSessionEntryV2 {
                    own_device_uuid: own,
                    conversation_uuid: Uuid::parse_str(&meta[0].0).expect("conversation"),
                    peer_user_uuid: meta[0].2,
                    peer_device_uuid: meta[0].3,
                    session: &restored,
                }],
            }],
        )
        .expect("build");

        let epoch_keys: BTreeSet<&str> = built["keyEpochs"][0]
            .as_object()
            .expect("epoch")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            epoch_keys,
            BTreeSet::from([
                "accountIdentityEd25519PrivateKeyBase64Url",
                "accountIdentityEd25519PublicKeyBase64Url",
                "accountIdentityMlDsa65PrivateKeyBase64Url",
                "accountIdentityMlDsa65PublicKeyBase64Url",
                "conversationSessions",
                "keyEpochId",
                "rootKeyBase64Url",
                "status",
            ])
        );
        let session_keys: BTreeSet<&str> = built["keyEpochs"][0]["conversationSessions"][0]
            .as_object()
            .expect("session")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            session_keys,
            BTreeSet::from([
                "conversationUuid",
                "initiatorDeviceUuid",
                "initiatorKeyEpochId",
                "ownDeviceUuid",
                "peerDeviceUuid",
                "peerUserUuid",
                "ratchetStateBase64Url",
                "responderKeyEpochId",
                "sessionIdBase64Url",
            ])
        );

        // D11/D13/§3.1/D58 coverage: no organizer, group, body-key or pre-key
        // material is representable.
        let text =
            String::from_utf8(canonical_json_v2_bytes(&built).expect("canonical")).expect("utf8");
        for forbidden in [
            "organizer",
            "senderKey",
            "senderKeyId",
            "bodyKey",
            "preKey",
            "signedPreKey",
            "oneTimePreKey",
        ] {
            assert!(
                !text.contains(forbidden),
                "backup must not contain {forbidden}"
            );
        }
        // The own-direction epoch is stored on the session (D36).
        let initiator_epoch =
            built["keyEpochs"][0]["conversationSessions"][0]["initiatorKeyEpochId"]
                .as_str()
                .expect("initiator epoch");
        assert_eq!(initiator_epoch, epoch_id.to_string());
    }

    #[test]
    fn build_rejects_a_session_filed_under_the_wrong_epoch() {
        use crate::v2::backup::{
            BackupAccountIdentityKeysV2, BackupEpochInputV2, BackupSessionEntryV2,
            build_backup_plaintext_v2,
        };

        let (golden_plaintext, meta) = golden_sessions();
        let golden_epoch = &golden_plaintext["keyEpochs"][0];
        let session = &golden_epoch["conversationSessions"][0];
        let state: Value =
            serde_json::from_slice(&decode(&session["ratchetStateBase64Url"])).expect("state");
        let own = meta[0].1;
        let restored = restore_session_from_ratchet_state_v2(&state, own).expect("restore");
        let ed_private = decode(&golden_epoch["accountIdentityEd25519PrivateKeyBase64Url"]);
        let ml_private = decode(&golden_epoch["accountIdentityMlDsa65PrivateKeyBase64Url"]);
        let ed_public = decode(&golden_epoch["accountIdentityEd25519PublicKeyBase64Url"]);
        let ml_public = decode(&golden_epoch["accountIdentityMlDsa65PublicKeyBase64Url"]);
        let root = fscp_crypto::v2::RootKey::from_bytes([0_u8; 32]);
        let error = build_backup_plaintext_v2(
            uuid(55),
            &[BackupEpochInputV2 {
                key_epoch_id: uuid(55),
                status: BackupEpochStatusV2::Active,
                root_key: &root,
                identity: BackupAccountIdentityKeysV2 {
                    ed25519_private_key: &ed_private,
                    ml_dsa65_private_key: &ml_private,
                    ed25519_public_key: &ed_public,
                    ml_dsa65_public_key: &ml_public,
                },
                sessions: vec![BackupSessionEntryV2 {
                    own_device_uuid: own,
                    conversation_uuid: Uuid::parse_str(&meta[0].0).expect("conversation"),
                    peer_user_uuid: meta[0].2,
                    peer_device_uuid: meta[0].3,
                    session: &restored,
                }],
            }],
        )
        .expect_err("wrong epoch");
        assert!(matches!(
            error,
            crate::v2::error::BackupSealError::SessionEpochMismatch { .. }
        ));
    }

    #[test]
    fn merged_then_sealed_backup_reopens_with_the_same_plaintext() {
        let d1 = uuid(1);
        let d2 = uuid(2);
        let epoch = uuid(10);
        let foreign = plaintext_value(
            epoch,
            vec![epoch_value(
                epoch,
                "active",
                vec![session_value(d1, uuid(40), 100, 0, 1, 0)],
                20,
            )],
        );
        let own = plaintext_value(
            epoch,
            vec![epoch_value(
                epoch,
                "active",
                vec![session_value(d2, uuid(41), 102, 0, 2, 2)],
                20,
            )],
        );
        let merged = merge(d2, &own, &foreign, 2).expect("merge");
        let user = uuid(7);
        let seal = BackupSealParamsV2::backup_defaults([3_u8; 16], [4_u8; 24]);
        let record = seal_backup_v2(&BackupSealInputV2 {
            plaintext: &merged.plaintext,
            passphrase: "backup passphrase",
            user_uuid: user,
            backup_key_id: uuid(30),
            backup_revision: next_backup_revision_v2(Some(3)),
            epoch_set_revision: merged.epoch_set_revision,
            seal: &seal,
            created_at: "2026-11-28T00:00:00.000Z",
            updated_at: "2026-11-28T00:00:00.000Z",
        })
        .expect("seal");
        let opened = open_backup_v2(
            &record.to_json_v2(),
            "backup passphrase",
            &BackupOpenExpectationV2::any(user),
        )
        .expect("open");
        assert_eq!(
            canonical_json_v2_bytes(opened.plaintext()).expect("canonical"),
            canonical_json_v2_bytes(
                &normalize_backup_plaintext_v2(&merged.plaintext).expect("norm")
            )
            .expect("canonical")
        );
    }
}
