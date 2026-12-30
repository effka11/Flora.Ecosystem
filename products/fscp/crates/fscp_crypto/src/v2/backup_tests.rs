//! §10 backup/recovery KDF goldens and AEAD integration.

#[cfg(test)]
mod backup_golden {
    use std::path::PathBuf;

    use serde_json::Value;

    use fscp_core::v2::ids::{decode_base64url_strict_v2, encode_base64url_v2};

    use crate::v2::V2CryptoError;
    use crate::v2::aead::aead_decrypt_v2;
    use crate::v2::backup::{
        backup_kdf_input_v2, derive_backup_key_v2, derive_recovery_key_v2,
        normalize_recovery_phrase_v2, recovery_kdf_input_v2,
    };

    const GOLDEN: &str = "goldens/backup_v2.json";

    fn harness_root() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../../../../tools/fscp_harness");
        path
    }

    fn golden() -> Value {
        let path = harness_root().join(GOLDEN);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("invalid {}: {error}", path.display()))
    }

    fn text<'a>(value: &'a Value, field: &str) -> &'a str {
        value[field].as_str().expect(field)
    }

    fn number(value: &Value, field: &str) -> u64 {
        value[field].as_u64().expect(field)
    }

    fn hex(value: &[u8]) -> String {
        value.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn bytes32(value: &str) -> Vec<u8> {
        decode_base64url_strict_v2(value).expect("base64url")
    }

    fn params(record: &Value) -> (&str, [u8; 16], u32, u32, u32) {
        let kdf = &record["kdf"];
        let salt: [u8; 16] = decode_base64url_strict_v2(text(kdf, "saltBase64Url"))
            .expect("salt")
            .as_slice()
            .try_into()
            .expect("16-byte salt");
        (
            text(kdf, "name"),
            salt,
            u32::try_from(number(kdf, "memoryKiB")).expect("memory"),
            u32::try_from(number(kdf, "iterations")).expect("iterations"),
            u32::try_from(number(kdf, "parallelism")).expect("parallelism"),
        )
    }

    #[test]
    fn backup_kdf_matches_harness_and_never_normalizes() {
        let golden = golden();
        let record = &golden["backup"]["record"];
        let (name, salt, memory, iterations, parallelism) = params(record);
        assert_eq!(name, "argon2id");
        let passphrase = text(&golden["kdfInputs"], "backupPassphrase");
        let key = derive_backup_key_v2(passphrase, &salt, memory, iterations, parallelism)
            .expect("backup key");
        assert_eq!(hex(&key[..]), text(&golden["kdfInputs"], "backupKeyHex"));
        assert_eq!(
            backup_kdf_input_v2(passphrase),
            decode_base64url_strict_v2(text(&golden["kdfInputs"], "backupPassphraseBase64Url"))
                .expect("input")
        );

        let decomposed = derive_backup_key_v2(
            "backup passphra\u{0065}\u{0301}se — exact UTF-8, no NFC",
            &salt,
            memory,
            iterations,
            parallelism,
        )
        .expect("decomposed KDF");
        assert_eq!(
            hex(&decomposed[..]),
            text(&golden["kdfInputs"], "decomposedPassphraseKeyHex")
        );
        assert_ne!(decomposed[..], key[..], "KDF input is not normalized");

        let account = derive_backup_key_v2(
            "account-password-never-used-for-backup",
            &salt,
            memory,
            iterations,
            parallelism,
        )
        .expect("account password KDF");
        assert_eq!(
            hex(&account[..]),
            text(&golden["kdfInputs"], "accountPasswordKeyHex")
        );
        assert_ne!(
            account[..],
            key[..],
            "account password never opens the backup"
        );
    }

    #[test]
    fn backup_ciphertext_opens_with_the_pinned_kdf_and_aad() {
        let golden = golden();
        let record = &golden["backup"]["record"];
        let (_, salt, memory, iterations, parallelism) = params(record);
        let key = derive_backup_key_v2(
            text(&golden["kdfInputs"], "backupPassphrase"),
            &salt,
            memory,
            iterations,
            parallelism,
        )
        .expect("backup key");
        let nonce: [u8; 24] = decode_base64url_strict_v2(text(&record["aead"], "nonceBase64Url"))
            .expect("nonce")
            .as_slice()
            .try_into()
            .expect("24 bytes");
        let ciphertext =
            decode_base64url_strict_v2(text(record, "ciphertextBase64Url")).expect("ciphertext");
        let plaintext = aead_decrypt_v2(
            &key,
            &nonce,
            text(&golden["backup"], "aad").as_bytes(),
            &ciphertext,
        )
        .expect("backup opens");
        assert_eq!(
            plaintext,
            decode_base64url_strict_v2(text(&golden["plaintext"], "canonicalBase64Url"))
                .expect("plaintext")
        );
        let mut tampered = plaintext.clone();
        tampered[0] ^= 0x01;
        assert!(matches!(
            aead_decrypt_v2(
                &key,
                &nonce,
                text(&golden["backup"], "aad").as_bytes(),
                &tampered
            ),
            Err(V2CryptoError::AeadAuthentication)
        ));
    }

    #[test]
    fn recovery_kdf_and_normalization_match_harness() {
        let golden = golden();
        let record = &golden["recovery"]["record"];
        let (_, salt, memory, iterations, parallelism) = params(record);
        assert!(iterations >= 4, "recovery minimum is 4");
        let phrase = text(&golden["kdfInputs"], "recoveryPhrase");
        assert_eq!(
            normalize_recovery_phrase_v2(phrase),
            text(&golden["kdfInputs"], "normalizedRecoveryPhrase")
        );
        assert_eq!(
            recovery_kdf_input_v2(phrase),
            decode_base64url_strict_v2(text(&golden["kdfInputs"], "recoveryKdfInputBase64Url"))
                .expect("input")
        );
        let key = derive_recovery_key_v2(phrase, &salt, memory, iterations, parallelism)
            .expect("recovery key");
        assert_eq!(hex(&key[..]), text(&golden["kdfInputs"], "recoveryKeyHex"));
        let nonce: [u8; 24] = decode_base64url_strict_v2(text(&record["aead"], "nonceBase64Url"))
            .expect("nonce")
            .as_slice()
            .try_into()
            .expect("24 bytes");
        let plaintext = aead_decrypt_v2(
            &key,
            &nonce,
            text(&golden["recovery"], "aad").as_bytes(),
            &decode_base64url_strict_v2(text(record, "ciphertextBase64Url")).expect("ciphertext"),
        )
        .expect("recovery opens");
        assert_eq!(
            plaintext,
            decode_base64url_strict_v2(text(&golden["plaintext"], "canonicalBase64Url"))
                .expect("plaintext")
        );

        for (input, expected) in golden["kdfInputs"]["normalizationCases"]
            .as_array()
            .expect("cases")
            .iter()
            .map(|case| (text(case, "input"), text(case, "normalized")))
        {
            assert_eq!(normalize_recovery_phrase_v2(input), expected);
        }
    }

    #[test]
    fn kdf_minimums_and_salt_length_are_enforced() {
        let golden = golden();
        let (_, salt, memory, iterations, parallelism) = params(&golden["backup"]["record"]);
        assert!(matches!(
            derive_backup_key_v2("pass", &salt, memory - 1, iterations, parallelism),
            Err(V2CryptoError::KdfParameters(_))
        ));
        assert!(matches!(
            derive_backup_key_v2("pass", &salt, memory, 2, parallelism),
            Err(V2CryptoError::KdfParameters(_))
        ));
        assert!(matches!(
            derive_backup_key_v2("pass", &salt, memory, iterations, 0),
            Err(V2CryptoError::KdfParameters(_))
        ));
        let short_salt = &salt[..15];
        assert!(matches!(
            derive_backup_key_v2("pass", short_salt, memory, iterations, parallelism),
            Err(V2CryptoError::KdfParameters(_))
        ));
        assert!(matches!(
            derive_recovery_key_v2("word word", &salt, memory, 3, parallelism),
            Err(V2CryptoError::KdfParameters(_))
        ));
        assert_eq!(
            encode_base64url_v2(&bytes32(text(
                &golden["unlockComplete"]["fields"],
                "epochSetHashBase64Url"
            ))),
            text(&golden["unlockComplete"]["fields"], "epochSetHashBase64Url")
        );
    }
}
