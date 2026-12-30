//! FCS-2 primitive tests against the independent Python harness goldens.
//!
//! The body is wrapped in a `#[cfg(test)]` item so `tools/check_fscp_purity.mjs`
//! masks the runtime golden reads: shipped code stays I/O-free.
//!
//! Ratchet coverage split:
//!
//! - golden-covered by `goldens/ratchet_v2.json`: `KDF_RK` for the initial root
//!   key (`inputs.rootKeyHex` × `inputs.dhOutHex`) and for the rekey step
//!   (`inputs.rekeyDhOutHex`), plus three `KDF_CK` steps and the resulting final
//!   chain key (`initialKdf`, `chain`, `rekey`). These KDF values are the entire
//!   independent ratchet pin the golden carries; it has no DH keypairs, headers
//!   or skipped-key data, so it cannot cover more than the KDF steps.
//! - local round-trip only (no independent golden): header field shaping,
//!   skipped-key handling and jump limits, duplicate/stale classification, and
//!   DH-ratchet state transitions. Those are exercised by the `fscp-client` v2
//!   tests. The full N-step ratchet golden is consolidated in `FCS2-6`, not
//!   invented here.

#[cfg(test)]
mod golden {
    use std::path::PathBuf;

    use serde_json::Value;

    use crate::v2::V2CryptoError;
    use crate::v2::hybrid::{PqxdhClassicalSecret, combine_hybrid_secret, derive_root_key};
    use crate::v2::kdf::{ChainKey, RootKey, kdf_ck, kdf_rk};
    use crate::v2::ml_kem::{
        MlKem768Ciphertext, MlKem768DecapsulationKey, MlKem768EncapsulationKey,
    };
    use crate::v2::x25519::{X25519PublicKey, X25519SecretKey, diffie_hellman};

    fn harness_root() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../../../../tools/fscp_harness");
        path
    }

    fn read_json(relative: &str) -> Value {
        let path = harness_root().join(relative);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("invalid {}: {error}", path.display()))
    }

    fn hex_bytes(value: &str) -> Vec<u8> {
        assert!(value.len().is_multiple_of(2), "hex length must be even");
        value
            .as_bytes()
            .chunks(2)
            .map(|pair| {
                let digit = |byte: u8| match byte {
                    b'0'..=b'9' => byte - b'0',
                    b'a'..=b'f' => byte - b'a' + 10,
                    b'A'..=b'F' => byte - b'A' + 10,
                    other => panic!("invalid hex digit {}", other as char),
                };
                digit(pair[0]) * 16 + digit(pair[1])
            })
            .collect()
    }

    fn hex32(value: &str) -> [u8; 32] {
        hex_bytes(value).as_slice().try_into().expect("32 bytes")
    }

    fn assert_hex(label: &str, actual: &[u8], expected: &str) {
        assert_eq!(
            actual,
            hex_bytes(expected).as_slice(),
            "{label} must match the harness golden"
        );
    }

    /// FIPS 203 ACVP-Server vectors (`kat/ml_kem_768.json`): keyGen, Encaps, Decaps.
    #[test]
    fn ml_kem_768_acvp_kat() {
        let kat = read_json("kat/ml_kem_768.json");

        let key_gen = &kat["keyGen"];
        let d = hex_bytes(key_gen["d"].as_str().expect("d"));
        let z = hex_bytes(key_gen["z"].as_str().expect("z"));
        let mut seed = [0_u8; 64];
        seed[..32].copy_from_slice(&d);
        seed[32..].copy_from_slice(&z);

        let decapsulation_key = MlKem768DecapsulationKey::from_seed(&seed);
        assert_eq!(
            decapsulation_key.encapsulation_key().to_bytes().as_slice(),
            hex_bytes(key_gen["ek"].as_str().expect("keyGen.ek")).as_slice(),
            "ML-KEM-768 keyGen ek"
        );
        assert_seed_expands_to_golden_dk(key_gen, &seed);

        let encapsulation = &kat["encapsulation"];
        let encapsulation_key = MlKem768EncapsulationKey::from_bytes(&hex_bytes(
            encapsulation["ek"].as_str().expect("encapsulation.ek"),
        ))
        .expect("ACVP encapsulation key");
        let m = hex32(encapsulation["m"].as_str().expect("encapsulation.m"));
        let (ciphertext, shared_secret) = encapsulation_key.encapsulate_deterministic(&m);
        assert_hex(
            "ML-KEM-768 Encaps c",
            ciphertext.as_bytes(),
            encapsulation["c"].as_str().expect("encapsulation.c"),
        );
        assert_hex(
            "ML-KEM-768 Encaps k",
            shared_secret.as_bytes(),
            encapsulation["k"].as_str().expect("encapsulation.k"),
        );

        let (own_ciphertext, own_shared) = decapsulation_key
            .encapsulation_key()
            .encapsulate_deterministic(&m);
        assert_eq!(
            decapsulation_key.decapsulate(&own_ciphertext).as_bytes(),
            own_shared.as_bytes(),
            "ML-KEM-768 Decaps of the keyGen keypair"
        );

        let mut tampered = *own_ciphertext.as_bytes();
        tampered[0] ^= 0x01;
        let rejected = decapsulation_key.decapsulate(&MlKem768Ciphertext::from_array(tampered));
        assert_ne!(
            rejected.as_bytes(),
            own_shared.as_bytes(),
            "FIPS 203 implicit rejection must not return the original key"
        );

        decapsulation_kat(&kat);
    }

    /// The ACVP keyGen vector fixes `dk` in the legacy expanded encoding. Build
    /// the key through the production seed path (`d ‖ z`) and assert that its
    /// expansion is exactly the ACVP `dk`; the encoding itself is exposed only
    /// through the deprecated `ExpandedKeyEncoding` trait.
    #[expect(deprecated)]
    fn assert_seed_expands_to_golden_dk(key_gen: &Value, seed: &[u8; 64]) {
        use ml_kem::ExpandedKeyEncoding as _;

        let key = ml_kem::DecapsulationKey::<ml_kem::MlKem768>::from_seed(
            ml_kem::array::Array::from(*seed),
        );
        assert_eq!(
            &*key.to_expanded_bytes(),
            hex_bytes(key_gen["dk"].as_str().expect("keyGen.dk")).as_slice(),
            "ML-KEM-768 keyGen dk must be the expansion of d‖z"
        );
    }

    #[expect(deprecated)]
    fn decapsulation_kat(kat: &Value) {
        use ml_kem::{Decapsulate as _, ExpandedKeyEncoding as _};

        let group = &kat["decapsulation"];
        let encoded = hex_bytes(group["dk"].as_str().expect("decapsulation.dk"));
        let array = ml_kem::array::Array::try_from(encoded.as_slice()).expect("2400-byte dk");
        let key = ml_kem::DecapsulationKey::<ml_kem::MlKem768>::from_expanded_bytes(&array)
            .expect("valid expanded decapsulation key");
        let ciphertext = ml_kem::array::Array::try_from(
            hex_bytes(group["c"].as_str().expect("decapsulation.c")).as_slice(),
        )
        .expect("1088-byte ciphertext");
        let shared = key.decapsulate(&ciphertext);
        assert_hex(
            "ML-KEM-768 ACVP Decaps k",
            &shared,
            group["k"].as_str().expect("decapsulation.k"),
        );
    }

    /// `ratchet_v2.json`: KDF_RK, three KDF_CK steps and the rekey step.
    #[test]
    fn ratchet_kdf_matches_harness() {
        let golden = read_json("goldens/ratchet_v2.json");
        let root_key = RootKey::from_bytes(hex32(
            golden["inputs"]["rootKeyHex"].as_str().expect("rootKeyHex"),
        ));
        let dh_out = hex32(golden["inputs"]["dhOutHex"].as_str().expect("dhOutHex"));

        let (next_root, chain) = kdf_rk(&root_key, &dh_out).expect("KDF_RK");
        assert_hex(
            "KDF_RK next root",
            next_root.as_bytes(),
            golden["initialKdf"]["nextRootKeyHex"]
                .as_str()
                .expect("nextRootKeyHex"),
        );
        assert_hex(
            "KDF_RK chain",
            chain.as_bytes(),
            golden["initialKdf"]["chainKeyHex"]
                .as_str()
                .expect("chainKeyHex"),
        );

        let mut current: ChainKey = chain;
        for (index, expected) in golden["chain"]["messageKeysHex"]
            .as_array()
            .expect("messageKeysHex")
            .iter()
            .enumerate()
        {
            let (message_key, next_chain) = kdf_ck(&current).expect("KDF_CK");
            assert_hex(
                &format!("KDF_CK message key {index}"),
                message_key.as_bytes(),
                expected.as_str().expect("message key hex"),
            );
            current = next_chain;
        }
        assert_hex(
            "KDF_CK final chain",
            current.as_bytes(),
            golden["chain"]["finalChainKeyHex"]
                .as_str()
                .expect("finalChainKeyHex"),
        );

        let (rekey_root, rekey_chain) = kdf_rk(
            &next_root,
            &hex32(
                golden["inputs"]["rekeyDhOutHex"]
                    .as_str()
                    .expect("rekeyDhOutHex"),
            ),
        )
        .expect("KDF_RK rekey");
        assert_hex(
            "rekey next root",
            rekey_root.as_bytes(),
            golden["rekey"]["nextRootKeyHex"]
                .as_str()
                .expect("rekey nextRootKeyHex"),
        );
        assert_hex(
            "rekey chain",
            rekey_chain.as_bytes(),
            golden["rekey"]["chainKeyHex"]
                .as_str()
                .expect("rekey chainKeyHex"),
        );
    }

    #[test]
    fn x25519_rejects_all_zero_shared_secret() {
        let secret = X25519SecretKey::from_bytes([7_u8; 32]);
        let low_order = X25519PublicKey::from_bytes([0_u8; 32]);
        assert!(matches!(
            diffie_hellman(&secret, &low_order),
            Err(V2CryptoError::X25519WeakPublicKey)
        ));
    }

    #[test]
    fn hybrid_combiner_orders_classical_before_pq() {
        let secrets = [[1_u8; 32], [2_u8; 32], [3_u8; 32], [4_u8; 32], [5_u8; 32]]
            .map(X25519SecretKey::from_bytes);
        let dh1 = diffie_hellman(&secrets[0], &secrets[1].public_key()).expect("DH1");
        let dh2 = diffie_hellman(&secrets[0], &secrets[2].public_key()).expect("DH2");
        let dh3 = diffie_hellman(&secrets[0], &secrets[3].public_key()).expect("DH3");
        let dh4 = diffie_hellman(&secrets[0], &secrets[4].public_key()).expect("DH4");

        let classical = PqxdhClassicalSecret::with_one_time_pre_key(&dh1, &dh2, &dh3, &dh4);
        assert_eq!(
            classical.as_bytes().len(),
            crate::v2::PQXDH_CLASSICAL_SECRET_WITH_OPK_BYTES
        );

        let kem = MlKem768DecapsulationKey::from_seed(&[9_u8; 64]);
        let (_, pq) = kem
            .encapsulation_key()
            .encapsulate_deterministic(&[8_u8; 32]);
        let hybrid = combine_hybrid_secret(&classical, &pq);
        assert_eq!(hybrid.as_bytes().len(), 128 + 32);
        assert_eq!(&hybrid.as_bytes()[..128], classical.as_bytes());
        assert_eq!(&hybrid.as_bytes()[128..], pq.as_bytes());

        let root = derive_root_key(&hybrid, &[0_u8; 32]).expect("root KDF");
        assert_eq!(root.as_bytes().len(), crate::v2::ROOT_KEY_BYTES);
    }
}
