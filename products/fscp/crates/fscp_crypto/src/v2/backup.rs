//! FCS-2 backup/recovery KDF input and Argon2id (`fscp_v2.md` §10.1, §10.2).
//!
//! - backup: `Argon2id(password = UTF8(backup passphrase), salt, m, t, p, 32 B,
//!   version 0x13)`; exact UTF-8, no Unicode normalization, no domain prefix,
//!   never the account password (D40);
//! - recovery: the phrase is normalized trim → lowercase → NFC → collapse
//!   whitespace and then encoded as UTF-8.
//!
//! AAD (including `kdf.*`/`aead.name`) is built by `fscp_core::v2::backup`;
//! this module only produces the KDF input bytes and the 32-byte key.

use argon2::{Algorithm, Argon2, Params, Version};
use fscp_core::v2::backup::{
    ARGON2_OUTPUT_BYTES_V2, ARGON2_SALT_BYTES_V2, BACKUP_KDF_MAX_ITERATIONS_V2,
    BACKUP_KDF_MAX_MEMORY_KIB_V2, BACKUP_KDF_MIN_ITERATIONS_V2, BACKUP_KDF_MIN_MEMORY_KIB_V2,
    KDF_MIN_PARALLELISM_V2, RECOVERY_KDF_MIN_ITERATIONS_V2,
};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use super::error::V2CryptoError;

/// `UTF8(backup passphrase)` — exact bytes, no normalization or prefix (D40).
#[must_use]
pub fn backup_kdf_input_v2(passphrase: &str) -> Vec<u8> {
    passphrase.as_bytes().to_vec()
}

/// `trim → lowercase → NFC → collapse whitespace` (`fscp_v2.md` §10.2).
#[must_use]
pub fn normalize_recovery_phrase_v2(phrase: &str) -> String {
    let lowered = phrase.trim().to_lowercase();
    let normalized: String = lowered.nfc().collect();
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decoded `UTF8(normalized recovery phrase)` bytes used as the Argon2id password.
#[must_use]
pub fn recovery_kdf_input_v2(phrase: &str) -> Vec<u8> {
    normalize_recovery_phrase_v2(phrase).into_bytes()
}

fn derive_argon2id_v2(
    input: &[u8],
    salt: &[u8],
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
    minimum_iterations: u32,
) -> Result<Zeroizing<[u8; ARGON2_OUTPUT_BYTES_V2]>, V2CryptoError> {
    if salt.len() != ARGON2_SALT_BYTES_V2 {
        return Err(V2CryptoError::KdfParameters("salt must be 16 bytes"));
    }
    if memory_kib < BACKUP_KDF_MIN_MEMORY_KIB_V2 {
        return Err(V2CryptoError::KdfParameters("memoryKiB is below 65536"));
    }
    if memory_kib > BACKUP_KDF_MAX_MEMORY_KIB_V2 {
        return Err(V2CryptoError::KdfParameters("memoryKiB is above 262144"));
    }
    if iterations < minimum_iterations {
        return Err(V2CryptoError::KdfParameters(
            "iterations is below the v2 minimum",
        ));
    }
    if iterations > BACKUP_KDF_MAX_ITERATIONS_V2 {
        return Err(V2CryptoError::KdfParameters("iterations is above 16"));
    }
    if parallelism != KDF_MIN_PARALLELISM_V2 {
        return Err(V2CryptoError::KdfParameters("parallelism must be 1"));
    }
    let params = Params::new(
        memory_kib,
        iterations,
        parallelism,
        Some(ARGON2_OUTPUT_BYTES_V2),
    )
    .map_err(|_| V2CryptoError::KdfParameters("invalid Argon2id parameters"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut output = Zeroizing::new([0_u8; ARGON2_OUTPUT_BYTES_V2]);
    argon2
        .hash_password_into(input, salt, &mut output[..])
        .map_err(|_| V2CryptoError::KdfParameters("Argon2id failed"))?;
    Ok(output)
}

/// `backupKey = Argon2id(UTF8(passphrase), salt, …)` (§10.1).
///
/// # Errors
///
/// [`V2CryptoError::KdfParameters`] for a bad salt length, a value below the
/// §10.1 minimums or an Argon2id failure.
pub fn derive_backup_key_v2(
    passphrase: &str,
    salt: &[u8],
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
) -> Result<Zeroizing<[u8; ARGON2_OUTPUT_BYTES_V2]>, V2CryptoError> {
    derive_argon2id_v2(
        &backup_kdf_input_v2(passphrase),
        salt,
        memory_kib,
        iterations,
        parallelism,
        BACKUP_KDF_MIN_ITERATIONS_V2,
    )
}

/// `recoveryKey = Argon2id(UTF8(normalized phrase), salt, …)` (§10.2).
///
/// # Errors
///
/// [`V2CryptoError::KdfParameters`] for a bad salt length, a value below the
/// §10.2 minimums or an Argon2id failure.
pub fn derive_recovery_key_v2(
    phrase: &str,
    salt: &[u8],
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
) -> Result<Zeroizing<[u8; ARGON2_OUTPUT_BYTES_V2]>, V2CryptoError> {
    derive_argon2id_v2(
        &recovery_kdf_input_v2(phrase),
        salt,
        memory_kib,
        iterations,
        parallelism,
        RECOVERY_KDF_MIN_ITERATIONS_V2,
    )
}
