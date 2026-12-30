//! Unit tests for the pure local-material surface (`keys.ts` parity).
//!
//! There is no dedicated `keys.test.ts` in the SoT, so these tests pin the
//! behaviour the brief freezes: secret-length reduction, deterministic identity
//! creation from a scripted RNG, derived public key / base64url parity with
//! `fscp-crypto`, the fail-closed self-check, `Debug` redaction and the
//! profile-record codec.

use fscp_crypto::CryptoError;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::x25519::{X25519SecretKey, scalarmult_base};

use crate::local_material::{
    AGREEMENT_PRIVATE_KEY_BYTES, FscpDeviceKeys, FscpLocalMaterial, FscpLocalMaterialError,
    FscpProfileRecord, SIGNING_PRIVATE_KEY_BYTES, agreement_public_key_base64_url,
    agreement_scalar32_from_box_secret, create_initial_fscp_identity,
    derive_agreement_public_key_bytes, local_material_from_profile_record,
    local_material_self_check, profile_record_from_local_material,
};

/// Deterministic host CSPRNG: a plain byte counter.
fn sequence_random() -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
    let mut next = 0_u8;
    move |destination: &mut [u8]| {
        for slot in destination {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    }
}

/// Fixed material: a known agreement scalar and a known signing seed.
fn deterministic_material() -> FscpLocalMaterial {
    let agreement: [u8; AGREEMENT_PRIVATE_KEY_BYTES] = core::array::from_fn(|index| index as u8);
    let seed: [u8; 32] = core::array::from_fn(|index| 7 + index as u8);
    let signing = Ed25519Keypair::from_seed(&seed);
    FscpLocalMaterial::new(
        agreement,
        *signing.secret_key_bytes(),
        Some("device-1".to_string()),
    )
}

#[test]
fn agreement_scalar_accepts_a_32_byte_scalar() {
    let secret: [u8; AGREEMENT_PRIVATE_KEY_BYTES] = core::array::from_fn(|index| index as u8);
    let scalar = agreement_scalar32_from_box_secret(&secret).expect("32 bytes are a scalar");
    assert_eq!(*scalar, secret);
}

#[test]
fn agreement_scalar_takes_the_prefix_of_a_64_byte_secret() {
    let prefix: [u8; AGREEMENT_PRIVATE_KEY_BYTES] =
        core::array::from_fn(|index| (index as u8).wrapping_mul(3));
    let mut box_secret = [0_u8; 64];
    box_secret[..AGREEMENT_PRIVATE_KEY_BYTES].copy_from_slice(&prefix);
    box_secret[AGREEMENT_PRIVATE_KEY_BYTES..].fill(0xAA);

    let scalar = agreement_scalar32_from_box_secret(&box_secret).expect("64 bytes carry a scalar");
    assert_eq!(*scalar, prefix);
}

#[test]
fn agreement_scalar_rejects_every_other_length() {
    for length in [0_usize, 1, 31, 33, 63, 65] {
        let secret = vec![0_u8; length];
        assert_eq!(
            agreement_scalar32_from_box_secret(&secret).err(),
            Some(FscpLocalMaterialError::UnexpectedAgreementSecretLength),
            "length {length} must be rejected"
        );
    }
}

#[test]
fn create_initial_identity_draws_agreement_then_signing_seed() {
    let mut rng = sequence_random();
    let material = create_initial_fscp_identity(&mut rng).expect("test rng never fails");

    let expected_agreement: [u8; AGREEMENT_PRIVATE_KEY_BYTES] =
        core::array::from_fn(|index| index as u8);
    let expected_seed: [u8; 32] = core::array::from_fn(|index| (32 + index) as u8);
    let expected_signing = Ed25519Keypair::from_seed(&expected_seed);

    assert_eq!(material.agreement_private_key(), &expected_agreement);
    assert_eq!(
        material.signing_private_key(),
        &*expected_signing.secret_key_bytes()
    );
    assert_eq!(material.device_uuid_from_server(), None);
}

#[test]
fn created_material_has_the_libsodium_widths() {
    let mut rng = sequence_random();
    let material = create_initial_fscp_identity(&mut rng).expect("test rng never fails");

    assert_eq!(AGREEMENT_PRIVATE_KEY_BYTES, 32);
    assert_eq!(SIGNING_PRIVATE_KEY_BYTES, 64);
    assert_eq!(
        material.agreement_private_key().len(),
        AGREEMENT_PRIVATE_KEY_BYTES
    );
    assert_eq!(
        material.signing_private_key().len(),
        SIGNING_PRIVATE_KEY_BYTES
    );
}

#[test]
fn device_uuid_can_be_recorded_after_the_server_acknowledges() {
    let mut material = deterministic_material();
    material.set_device_uuid_from_server(Some("device-9".to_string()));
    assert_eq!(material.device_uuid_from_server(), Some("device-9"));

    material.set_device_uuid_from_server(None);
    assert_eq!(material.device_uuid_from_server(), None);
}

#[test]
fn derived_public_key_matches_scalarmult_base() {
    let material = deterministic_material();
    let secret = X25519SecretKey::from_bytes(*material.agreement_private_key());
    let expected = *scalarmult_base(&secret).as_bytes();

    let derived = derive_agreement_public_key_bytes(&material);
    assert_eq!(derived, expected);

    let encoded = agreement_public_key_base64_url(&material);
    assert_eq!(encoded, base64url::encode(&derived));
    assert!(!encoded.contains('='), "base64url must be unpadded");
}

#[test]
fn self_check_accepts_the_matching_server_key() {
    let material = deterministic_material();
    let server = derive_agreement_public_key_bytes(&material);
    assert!(local_material_self_check(&material, &server));
}

#[test]
fn self_check_rejects_another_server_key() {
    let material = deterministic_material();
    let mut server = derive_agreement_public_key_bytes(&material);
    server[0] ^= 0x01;
    assert!(!local_material_self_check(&material, &server));
}

#[test]
fn self_check_rejects_a_server_key_of_the_wrong_width() {
    let material = deterministic_material();
    for length in [0_usize, 31, 33] {
        let server = vec![0_u8; length];
        assert!(
            !local_material_self_check(&material, &server),
            "length {length} must fail"
        );
    }
}

#[test]
fn self_check_rejects_a_corrupted_signing_key() {
    let material = deterministic_material();
    let server = derive_agreement_public_key_bytes(&material);

    let mut corrupted_public = *material.signing_private_key();
    corrupted_public[40] ^= 0x01;
    let with_bad_public =
        FscpLocalMaterial::new(*material.agreement_private_key(), corrupted_public, None);
    assert!(
        !local_material_self_check(&with_bad_public, &server),
        "a public half that the seed does not derive must fail"
    );

    let mut corrupted_seed = *material.signing_private_key();
    corrupted_seed[0] ^= 0x01;
    let with_bad_seed =
        FscpLocalMaterial::new(*material.agreement_private_key(), corrupted_seed, None);
    assert!(
        !local_material_self_check(&with_bad_seed, &server),
        "a seed that no longer derives the public half must fail"
    );
}

#[test]
fn debug_does_not_leak_secret_bytes() {
    let material = deterministic_material();
    let debug = format!("{material:?}");

    assert!(
        debug.contains("agreement_private_key: \"<redacted>\""),
        "{debug}"
    );
    assert!(
        debug.contains("signing_private_key: \"<redacted>\""),
        "{debug}"
    );
    assert!(debug.contains("device-1"), "{debug}");
    assert!(
        !debug.contains(&base64url::encode(material.agreement_private_key())),
        "{debug}"
    );
    assert!(
        !debug.contains(&base64url::encode(material.signing_private_key())),
        "{debug}"
    );
}

#[test]
fn profile_record_round_trips_the_material() {
    let material = deterministic_material();
    let record = profile_record_from_local_material(&material);

    assert_eq!(
        record.agreement_private_b64,
        base64url::encode(material.agreement_private_key())
    );
    assert_eq!(
        record.signing_private_b64,
        base64url::encode(material.signing_private_key())
    );
    assert!(!record.agreement_private_b64.contains('='));
    assert!(!record.signing_private_b64.contains('='));

    let restored = local_material_from_profile_record(&record).expect("record decodes");
    assert_eq!(
        restored.agreement_private_key(),
        material.agreement_private_key()
    );
    assert_eq!(
        restored.signing_private_key(),
        material.signing_private_key()
    );
    assert_eq!(restored.device_uuid_from_server(), Some("device-1"));
}

#[test]
fn profile_record_treats_an_empty_device_as_none() {
    let material = deterministic_material();

    let mut record = profile_record_from_local_material(&material);
    record.device_uuid_from_server = Some(String::new());
    let restored = local_material_from_profile_record(&record).expect("record decodes");
    assert_eq!(restored.device_uuid_from_server(), None);

    record.device_uuid_from_server = None;
    let restored = local_material_from_profile_record(&record).expect("record decodes");
    assert_eq!(restored.device_uuid_from_server(), None);
}

#[test]
fn profile_record_uses_the_typescript_json_keys() {
    let material = deterministic_material();
    let record = profile_record_from_local_material(&material);
    let json = serde_json::to_string(&record).expect("record serializes");

    assert!(json.contains("\"agreementPrivateB64\""), "{json}");
    assert!(json.contains("\"signingPrivateB64\""), "{json}");
    assert!(
        json.contains("\"deviceUuidFromServer\":\"device-1\""),
        "{json}"
    );
    assert_eq!(
        serde_json::from_str::<FscpProfileRecord>(&json).expect("record deserializes"),
        record
    );

    let mut without_device = record;
    without_device.device_uuid_from_server = None;
    let json = serde_json::to_string(&without_device).expect("record serializes");
    assert!(json.contains("\"deviceUuidFromServer\":null"), "{json}");
}

#[test]
fn profile_record_rejects_malformed_fields() {
    let material = deterministic_material();
    let good = profile_record_from_local_material(&material);

    let bad_base64 = FscpProfileRecord {
        agreement_private_b64: "not base64!".to_string(),
        ..good.clone()
    };
    assert!(matches!(
        local_material_from_profile_record(&bad_base64),
        Err(FscpLocalMaterialError::Decode(_))
    ));

    let short_agreement = FscpProfileRecord {
        agreement_private_b64: base64url::encode(&[0_u8; 31]),
        ..good.clone()
    };
    assert_eq!(
        local_material_from_profile_record(&short_agreement).err(),
        Some(FscpLocalMaterialError::UnexpectedAgreementSecretLength)
    );

    let short_signing = FscpProfileRecord {
        signing_private_b64: base64url::encode(&[0_u8; 63]),
        ..good
    };
    assert_eq!(
        local_material_from_profile_record(&short_signing).err(),
        Some(FscpLocalMaterialError::UnexpectedSigningSecretLength)
    );
}

#[test]
fn legacy_profile_json_parses_without_the_device_fields() {
    let json = format!(
        "{{\"agreementPrivateB64\":\"{}\",\"signingPrivateB64\":\"{}\",\"deviceUuidFromServer\":null}}",
        base64url::encode(&[7_u8; 32]),
        base64url::encode(&[9_u8; 64]),
    );
    let record: FscpProfileRecord = serde_json::from_str(&json).expect("legacy record parses");
    assert!(record.device_agreement_private_b64.is_none());
    assert!(record.device_signing_private_b64.is_none());
    assert!(record.pending_device_epoch.is_none());

    let material = local_material_from_profile_record(&record).expect("legacy record decodes");
    assert!(material.device_keys().is_none());
    assert!(material.pending_device_epoch().is_none());
    // Device accessors fall back to the epoch halves exactly as before.
    assert_eq!(
        material.device_agreement_private_key(),
        material.agreement_private_key()
    );
    assert_eq!(
        material.device_signing_private_key(),
        material.signing_private_key()
    );
}

#[test]
fn device_keys_and_pending_epoch_round_trip() {
    let epoch = deterministic_material();
    let mut next = 0x80_u8;
    let mut rng = |destination: &mut [u8]| {
        for slot in destination {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    };
    let identity = create_initial_fscp_identity(&mut rng).expect("identity");
    let device = FscpDeviceKeys::from_epoch_material(&identity);
    let mut material = epoch.with_device_keys(device);
    let pending = "0193a1b2-7c4d-7e6f-8a9b-0c1d2e3f4a5b".to_string();
    material.set_pending_device_epoch(Some(pending.clone()));

    let record = profile_record_from_local_material(&material);
    assert!(record.device_agreement_private_b64.is_some());
    assert!(record.device_signing_private_b64.is_some());
    assert_eq!(
        record.pending_device_epoch.as_deref(),
        Some(pending.as_str())
    );

    let restored = local_material_from_profile_record(&record).expect("record decodes");
    let device = restored.device_keys().expect("device keys survive");
    assert_eq!(
        device.agreement_private_key(),
        identity.agreement_private_key()
    );
    assert_eq!(device.signing_private_key(), identity.signing_private_key());
    assert_eq!(restored.pending_device_epoch(), Some(pending.as_str()));
    // The epoch halves stay the epoch halves.
    assert_eq!(
        restored.agreement_private_key(),
        material.agreement_private_key()
    );
    assert_ne!(
        restored.agreement_private_key(),
        device.agreement_private_key()
    );
}

#[test]
fn a_partial_device_keypair_is_rejected() {
    let material = deterministic_material();
    let mut record = profile_record_from_local_material(&material);
    record.device_agreement_private_b64 = Some(base64url::encode(&[1_u8; 32]));
    assert_eq!(
        local_material_from_profile_record(&record).err(),
        Some(FscpLocalMaterialError::PartialDeviceKeys)
    );

    let mut record = profile_record_from_local_material(&material);
    record.device_signing_private_b64 = Some(base64url::encode(&[2_u8; 64]));
    assert_eq!(
        local_material_from_profile_record(&record).err(),
        Some(FscpLocalMaterialError::PartialDeviceKeys)
    );
}

#[test]
fn a_pending_epoch_must_be_a_uuid() {
    let material = deterministic_material();
    let mut record = profile_record_from_local_material(&material);
    record.pending_device_epoch = Some("not-a-uuid".to_string());
    assert_eq!(
        local_material_from_profile_record(&record).err(),
        Some(FscpLocalMaterialError::InvalidPendingDeviceEpoch)
    );
}

#[test]
fn rebuild_keeps_the_device_identity_and_pending_marker() {
    let mut next = 0x40_u8;
    let mut rng = |destination: &mut [u8]| {
        for slot in destination {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    };
    let identity = create_initial_fscp_identity(&mut rng).expect("identity");
    let mut material =
        deterministic_material().with_device_keys(FscpDeviceKeys::from_epoch_material(&identity));
    material.set_pending_device_epoch(Some("0193a1b2-7c4d-7e6f-8a9b-0c1d2e3f4a5b".to_string()));

    let rebuilt = material.with_device_uuid_from_server(Some("device-2".to_string()));
    assert_eq!(rebuilt.device_uuid_from_server(), Some("device-2"));
    assert!(rebuilt.device_keys().is_some());
    assert!(rebuilt.pending_device_epoch().is_some());
    assert_eq!(
        rebuilt.device_keys().expect("device").signing_private_key(),
        identity.signing_private_key()
    );

    let mut cleared =
        rebuilt.with_device_uuid_from_server(rebuilt.device_uuid_from_server().map(str::to_owned));
    cleared.set_pending_device_epoch(None);
    assert!(cleared.pending_device_epoch().is_none());
}
