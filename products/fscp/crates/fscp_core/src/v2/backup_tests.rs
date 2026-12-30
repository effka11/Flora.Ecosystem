//! §10 backup/recovery/unlock goldens from the independent Python harness.

#[cfg(test)]
mod backup_golden {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use crate::v2::backup::{
        ARGON2_SALT_BYTES_V2, BACKUP_AAD_DOMAIN_V2, BACKUP_KDF_MAX_ITERATIONS_V2,
        BACKUP_KDF_MAX_MEMORY_KIB_V2, BACKUP_KDF_MIN_ITERATIONS_V2, BACKUP_KDF_MIN_MEMORY_KIB_V2,
        BackupAadInputV2, BackupErrorV2, BackupKdfParamsV2, EpochSetEntryV2, MAX_BACKUP_BYTES_V2,
        MAX_BACKUP_EPOCH_BYTES_V2, MAX_BACKUP_PLAINTEXT_BYTES_V2, MAX_SESSION_STATE_BYTES_V2,
        MAX_SESSIONS_PER_EPOCH_V2, MAX_SKIPPED_KEYS_V2, RECOVERY_AAD_DOMAIN_V2,
        RECOVERY_KDF_MIN_ITERATIONS_V2, RecoveryAadInputV2, UnlockCompleteFieldsV2,
        UnlockIdentityKeyV2, backup_aad_v2, epoch_set_hash_v2, new_device_key_bundle_hash_v2,
        recovery_aad_v2, unlock_complete_payload_v2, unlock_identity_keys_hash_v2,
        validate_backup_plaintext_v2, validate_wordlist_metadata_v2,
    };
    use crate::v2::canonical::canonical_json_v2_bytes;
    use crate::v2::hybrid_signature::verify_hybrid_signature_v2;
    use crate::v2::ids::{decode_base64url_strict_v2, encode_base64url_v2};

    const GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/backup_v2.json");

    fn golden() -> Value {
        serde_json::from_str(GOLDEN).expect("backup golden")
    }

    fn text<'a>(value: &'a Value, field: &str) -> &'a str {
        value[field].as_str().expect(field)
    }

    fn number(value: &Value, field: &str) -> u64 {
        value[field].as_u64().expect(field)
    }

    fn bytes(value: &Value, field: &str) -> Vec<u8> {
        decode_base64url_strict_v2(text(value, field)).expect(field)
    }

    fn kdf_params(value: &Value) -> BackupKdfParamsV2<'_> {
        let kdf = &value["kdf"];
        BackupKdfParamsV2 {
            name: text(kdf, "name"),
            memory_kib: u32::try_from(number(kdf, "memoryKiB")).expect("memory"),
            iterations: u32::try_from(number(kdf, "iterations")).expect("iterations"),
            parallelism: u32::try_from(number(kdf, "parallelism")).expect("parallelism"),
            salt_base64_url: text(kdf, "saltBase64Url"),
        }
    }

    fn epoch_entries(plaintext: &Value) -> Vec<EpochSetEntryV2<'_>> {
        plaintext["keyEpochs"]
            .as_array()
            .expect("keyEpochs")
            .iter()
            .map(|epoch| EpochSetEntryV2 {
                key_epoch_id: text(epoch, "keyEpochId"),
                status: text(epoch, "status"),
                ed25519_public_key_base64_url: text(
                    epoch,
                    "accountIdentityEd25519PublicKeyBase64Url",
                ),
                ml_dsa65_public_key_base64_url: text(
                    epoch,
                    "accountIdentityMlDsa65PublicKeyBase64Url",
                ),
            })
            .collect()
    }

    #[test]
    fn backup_aad_and_kdf_metadata_match_harness() {
        let golden = golden();
        let record = &golden["backup"]["record"];
        let input = BackupAadInputV2 {
            user_uuid: text(record, "userUuid"),
            backup_revision: number(record, "backupRevision"),
            backup_key_id: text(record, "backupKeyId"),
            primary_key_epoch_id: text(record, "primaryKeyEpochId"),
            epoch_set_revision: number(record, "epochSetRevision"),
            epoch_set_hash_base64_url: text(record, "epochSetHashBase64Url"),
            kdf: kdf_params(record),
            aead_name: text(&record["aead"], "name"),
        };
        let aad = backup_aad_v2(&input).expect("backup AAD");
        assert_eq!(aad, text(&golden["backup"], "aad"));
        assert!(aad.starts_with(BACKUP_AAD_DOMAIN_V2));
        assert_eq!(aad.matches(" | ").count(), 12);
        let salt = input.kdf.validate(false).expect("KDF minimums");
        assert_eq!(salt.len(), ARGON2_SALT_BYTES_V2);
        assert_eq!(
            input.kdf.memory_kib, BACKUP_KDF_MIN_MEMORY_KIB_V2,
            "golden uses the minimum memory"
        );
        assert!(input.kdf.iterations >= BACKUP_KDF_MIN_ITERATIONS_V2);

        let mut weak = input;
        weak.kdf.memory_kib = BACKUP_KDF_MIN_MEMORY_KIB_V2 - 1;
        assert!(matches!(
            backup_aad_v2(&weak),
            Err(BackupErrorV2::KdfNotAllowed("kdf.memoryKiB"))
        ));
        let mut downgraded = input;
        downgraded.aead_name = "aes-gcm";
        assert!(matches!(
            backup_aad_v2(&downgraded),
            Err(BackupErrorV2::KdfNotAllowed("aead.name"))
        ));
        let mut excessive_memory = input;
        excessive_memory.kdf.memory_kib = BACKUP_KDF_MAX_MEMORY_KIB_V2 + 1;
        assert!(matches!(
            backup_aad_v2(&excessive_memory),
            Err(BackupErrorV2::KdfNotAllowed("kdf.memoryKiB"))
        ));
        let mut excessive_iterations = input;
        excessive_iterations.kdf.iterations = BACKUP_KDF_MAX_ITERATIONS_V2 + 1;
        assert!(matches!(
            backup_aad_v2(&excessive_iterations),
            Err(BackupErrorV2::KdfNotAllowed("kdf.iterations"))
        ));
        let mut parallel = input;
        parallel.kdf.parallelism = 2;
        assert!(matches!(
            backup_aad_v2(&parallel),
            Err(BackupErrorV2::KdfNotAllowed("kdf.parallelism"))
        ));
        let mut rolled = input;
        rolled.backup_revision += 1;
        assert_ne!(backup_aad_v2(&rolled).expect("AAD"), aad);
    }

    #[test]
    fn recovery_aad_and_wordlist_match_harness() {
        let golden = golden();
        let record = &golden["recovery"]["record"];
        let input = RecoveryAadInputV2 {
            user_uuid: text(record, "userUuid"),
            recovery_revision: number(record, "recoveryRevision"),
            recovery_key_id: text(record, "recoveryKeyId"),
            primary_key_epoch_id: text(record, "primaryKeyEpochId"),
            epoch_set_revision: number(record, "epochSetRevision"),
            epoch_set_hash_base64_url: text(record, "epochSetHashBase64Url"),
            wordlist_id: text(&record["wordlist"], "id"),
            wordlist_words_count: number(&record["wordlist"], "wordsCount"),
            kdf: kdf_params(record),
            aead_name: text(&record["aead"], "name"),
        };
        let aad = recovery_aad_v2(&input).expect("recovery AAD");
        assert_eq!(aad, text(&golden["recovery"], "aad"));
        assert!(aad.starts_with(RECOVERY_AAD_DOMAIN_V2));
        assert_eq!(aad.matches(" | ").count(), 14);
        assert!(aad.contains("| flora-recovery-en-v2 | 24 |"));
        assert!(input.kdf.iterations >= RECOVERY_KDF_MIN_ITERATIONS_V2);

        assert!(matches!(
            validate_wordlist_metadata_v2("flora-recovery-ru-v2", 24),
            Err(BackupErrorV2::WordlistAadMismatch("wordlist.id"))
        ));
        assert!(matches!(
            validate_wordlist_metadata_v2("flora-recovery-en-v2", 12),
            Err(BackupErrorV2::WordlistAadMismatch("wordlist.wordsCount"))
        ));
        let mut rolled = input;
        rolled.recovery_revision += 1;
        assert_ne!(recovery_aad_v2(&rolled).expect("AAD"), aad);
    }

    #[test]
    fn epoch_set_commitment_matches_harness() {
        let golden = golden();
        let plaintext = &golden["plaintext"]["object"];
        let entries = epoch_entries(plaintext);
        let hash = epoch_set_hash_v2(text(plaintext, "primaryKeyEpochId"), &entries)
            .expect("epochSetHash");
        assert_eq!(hash, text(&golden["epochSetCommitment"], "hashBase64Url"));
        assert_eq!(
            hash,
            text(&golden["backup"]["record"], "epochSetHashBase64Url")
        );
        let mut reversed = entries.clone();
        reversed.reverse();
        assert_eq!(
            epoch_set_hash_v2(text(plaintext, "primaryKeyEpochId"), &reversed)
                .expect("sorted hash"),
            hash,
            "keyEpochs are sorted before hashing"
        );
        let mut duplicate = entries.clone();
        duplicate.push(entries[0]);
        assert!(matches!(
            epoch_set_hash_v2(text(plaintext, "primaryKeyEpochId"), &duplicate),
            Err(BackupErrorV2::ManifestMismatch("duplicate keyEpochId"))
        ));
        let mut status_changed = entries;
        status_changed[1].status = "retired";
        assert_ne!(
            epoch_set_hash_v2(text(plaintext, "primaryKeyEpochId"), &status_changed)
                .expect("status hash"),
            hash,
            "status is part of the commitment"
        );
    }

    #[test]
    fn backup_plaintext_is_strict_canonical_and_within_limits() {
        let golden = golden();
        let plaintext = &golden["plaintext"]["object"];
        validate_backup_plaintext_v2(plaintext).expect("valid plaintext");
        let canonical = canonical_json_v2_bytes(plaintext).expect("canonical");
        assert_eq!(
            encode_base64url_v2(&canonical),
            text(&golden["plaintext"], "canonicalBase64Url")
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(&canonical)),
            text(&golden["plaintext"], "canonicalSha256Hex")
        );
        assert!(canonical.len() <= MAX_BACKUP_PLAINTEXT_BYTES_V2);
        assert_eq!(MAX_BACKUP_BYTES_V2, 12 * 1024 * 1024);
        assert_eq!(MAX_BACKUP_EPOCH_BYTES_V2, 4 * 1024 * 1024);
        assert_eq!(MAX_SESSION_STATE_BYTES_V2, 98_304);
        assert_eq!(MAX_SESSIONS_PER_EPOCH_V2, 256);
        assert_eq!(MAX_SKIPPED_KEYS_V2, 512);

        let mut missing = plaintext.clone();
        missing["keyEpochs"][0]
            .as_object_mut()
            .expect("epoch")
            .remove("rootKeyBase64Url");
        assert!(matches!(
            validate_backup_plaintext_v2(&missing),
            Err(BackupErrorV2::MalformedPlaintext(_))
        ));
        let mut unknown = plaintext.clone();
        unknown["extra"] = json!(1);
        assert!(validate_backup_plaintext_v2(&unknown).is_err());

        let mut oversized = plaintext.clone();
        oversized["keyEpochs"][0]["conversationSessions"][0]["ratchetStateBase64Url"] =
            json!("A".repeat(MAX_SESSION_STATE_BYTES_V2 + 1));
        assert!(matches!(
            validate_backup_plaintext_v2(&oversized),
            Err(BackupErrorV2::TooLarge("ratchetStateBase64Url"))
        ));
    }

    #[test]
    fn ratchet_state_skipped_cap_and_canonical_form() {
        let golden = golden();
        let plaintext = &golden["plaintext"]["object"];
        let session = &plaintext["keyEpochs"][0]["conversationSessions"][0];
        let state_bytes = bytes(session, "ratchetStateBase64Url");
        let mut state: Value = serde_json::from_slice(&state_bytes).expect("state");

        let entry = state["skipped"]
            .as_array()
            .expect("skipped")
            .first()
            .cloned()
            .expect("skipped entry");
        state["skipped"] = Value::Array(vec![entry; MAX_SKIPPED_KEYS_V2 + 1]);
        let canonical = canonical_json_v2_bytes(&state).expect("canonical state");
        let mut over = plaintext.clone();
        over["keyEpochs"][0]["conversationSessions"][0]["ratchetStateBase64Url"] =
            json!(encode_base64url_v2(&canonical));
        assert!(matches!(
            validate_backup_plaintext_v2(&over),
            Err(BackupErrorV2::TooLarge("skipped keys"))
        ));

        let mut non_canonical = state_bytes.clone();
        non_canonical.insert(1, b' ');
        let mut spaced = plaintext.clone();
        spaced["keyEpochs"][0]["conversationSessions"][0]["ratchetStateBase64Url"] =
            json!(encode_base64url_v2(&non_canonical));
        assert!(matches!(
            validate_backup_plaintext_v2(&spaced),
            Err(BackupErrorV2::MalformedPlaintext(_))
        ));
    }

    #[test]
    fn unlock_complete_payload_hashes_and_signatures_match_harness() {
        let golden = golden();
        let unlock = &golden["unlockComplete"];
        let keys: Vec<UnlockIdentityKeyV2<'_>> = unlock["epochIdentityPublicKeys"]
            .as_array()
            .expect("keys")
            .iter()
            .map(|key| UnlockIdentityKeyV2 {
                key_epoch_id: text(key, "keyEpochId"),
                ed25519_public_key_base64_url: text(key, "epochAccountIdentityPublicKeyBase64Url"),
                ml_dsa65_public_key_base64_url: text(
                    key,
                    "epochAccountIdentityMlDsa65PublicKeyBase64Url",
                ),
            })
            .collect();
        let identity_hash = unlock_identity_keys_hash_v2(&keys).expect("identity hash");
        assert_eq!(
            identity_hash,
            text(unlock, "epochIdentityPublicKeysHashBase64Url")
        );
        let canonical_bundle = bytes(unlock, "newDeviceKeyBundleCanonicalBase64Url");
        assert_eq!(
            new_device_key_bundle_hash_v2(&canonical_bundle),
            text(unlock, "newDeviceKeyBundleHashBase64Url")
        );

        let fields = &unlock["fields"];
        let recovered: Vec<&str> = fields["recoveredKeyEpochIds"]
            .as_array()
            .expect("recovered ids")
            .iter()
            .map(|value| value.as_str().expect("id"))
            .collect();
        let input = UnlockCompleteFieldsV2 {
            user_uuid: text(fields, "userUuid"),
            reset_request_id: text(fields, "resetRequestId"),
            challenge_id: text(fields, "challengeId"),
            backup_key_id: text(fields, "backupKeyId"),
            backup_revision: number(fields, "backupRevision"),
            primary_key_epoch_id: text(fields, "primaryKeyEpochId"),
            epoch_set_revision: number(fields, "epochSetRevision"),
            epoch_set_hash_base64_url: text(fields, "epochSetHashBase64Url"),
            recovered_key_epoch_ids: &recovered,
            epoch_identity_public_keys_hash_base64_url: text(
                fields,
                "epochIdentityPublicKeysHashBase64Url",
            ),
            new_device_key_bundle_hash_base64_url: text(fields, "newDeviceKeyBundleHashBase64Url"),
        };
        let payload = unlock_complete_payload_v2(&input).expect("payload");
        assert_eq!(payload, text(unlock, "payload"));
        assert_eq!(payload.matches(" | ").count(), 11);

        let mut rolled = input;
        rolled.backup_revision += 1;
        assert_ne!(
            unlock_complete_payload_v2(&rolled).expect("payload"),
            payload
        );
        let duplicate = [recovered[0], recovered[0]];
        let mut duplicated = input;
        duplicated.recovered_key_epoch_ids = &duplicate;
        assert!(unlock_complete_payload_v2(&duplicated).is_err());

        for signature in unlock["epochUnlockSignatures"]
            .as_array()
            .expect("signatures")
        {
            let epoch = text(signature, "keyEpochId");
            let public = &unlock["epochUnlockPublicKeys"][epoch];
            let ed25519: [u8; 32] = bytes(public, "ed25519Base64Url")
                .as_slice()
                .try_into()
                .expect("Ed25519 key");
            let ml_dsa = bytes(public, "mlDsa65Base64Url");
            let ed_signature: [u8; 64] = bytes(signature, "ed25519Base64Url")
                .as_slice()
                .try_into()
                .expect("Ed25519 signature");
            let ml_signature = bytes(signature, "mlDsa65Base64Url");
            verify_hybrid_signature_v2(
                &ed25519,
                &ml_dsa,
                payload.as_bytes(),
                &ed_signature,
                &ml_signature,
            )
            .expect("both unlock signature halves verify the payload");
        }
    }
}
