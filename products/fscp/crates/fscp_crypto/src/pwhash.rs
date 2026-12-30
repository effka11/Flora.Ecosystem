//! Argon2id password KDF — libsodium sumo `crypto_pwhash` with `crypto_pwhash_ALG_ARGON2ID13`.
//!
//! FSCP key/recovery backups are sealed with a single Argon2id lane
//! (`products/fscp/ts/src/kdf.ts`, `documents/security/e2e_security.md`); libsodium
//! cannot do anything else in `crypto_pwhash`, so parallelism is fixed at 1 here as
//! well. A different lane count derives a different key, which would make a valid
//! backup look unreadable.
//!
//! Parameter mapping to the `argon2` crate (`Argon2::new(Argon2id, V0x13, params)`):
//!
//! | libsodium `crypto_pwhash` | crate `Params` |
//! | --- | --- |
//! | `opslimit` (passes) | `t_cost`, unchanged |
//! | `memlimit` (bytes) | `m_cost = memlimit / 1024` (1 KiB blocks, floor as in libsodium) |
//! | lane count (always 1) | `p_cost = 1` |
//! | `ALG_ARGON2ID13` | `Algorithm::Argon2id` + `Version::V0x13` |
//! | `outlen` | `output_len` |

use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

use crate::error::CryptoError;

/// libsodium `crypto_pwhash_ALG_ARGON2ID13`.
pub const PWHASH_ALG_ARGON2ID13: u32 = 2;
/// libsodium `crypto_pwhash_SALTBYTES`.
pub const PWHASH_SALT_BYTES: usize = 16;
/// libsodium `crypto_pwhash_BYTES_MIN`.
pub const PWHASH_BYTES_MIN: usize = 16;
/// libsodium `crypto_pwhash_argon2id_OPSLIMIT_MIN`.
pub const PWHASH_OPSLIMIT_MIN: u64 = 1;
/// libsodium `crypto_pwhash_argon2id_MEMLIMIT_MIN`, in bytes.
pub const PWHASH_MEMLIMIT_MIN: u64 = 8 * 1024;
/// Upper bound of `opslimit` accepted from a backup record (16 passes).
pub const PWHASH_OPSLIMIT_MAX: u64 = 16;
/// Upper bound of `memlimit` accepted from a backup record (256 MiB).
pub const PWHASH_MEMLIMIT_MAX: u64 = 262_144 * 1024;
/// The only lane count FSCP backups are sealed with (`kdf.ts`).
pub const PWHASH_PARALLELISM: u32 = 1;

/// libsodium `crypto_pwhash` for `crypto_pwhash_ALG_ARGON2ID13`.
///
/// The returned key material is zeroized on drop.
///
/// # Errors
///
/// [`CryptoError::Length`] when `salt` is not exactly 16 bytes, and
/// [`CryptoError::PwhashParameters`] for an algorithm other than Argon2id13, an
/// output shorter than 16 bytes, or limits below the libsodium minimums.
/// [`CryptoError::PwhashDerivation`] when the derivation itself fails.
pub fn crypto_pwhash(
    output_len: usize,
    password: &[u8],
    salt: &[u8],
    ops_limit: u64,
    mem_limit_bytes: u64,
    algorithm: u32,
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    if algorithm != PWHASH_ALG_ARGON2ID13 {
        return Err(CryptoError::PwhashParameters);
    }
    if salt.len() != PWHASH_SALT_BYTES {
        return Err(CryptoError::Length {
            context: "pwhash salt",
            expected: PWHASH_SALT_BYTES,
            actual: salt.len(),
        });
    }
    if output_len < PWHASH_BYTES_MIN
        || ops_limit < PWHASH_OPSLIMIT_MIN
        || mem_limit_bytes < PWHASH_MEMLIMIT_MIN
        || ops_limit > PWHASH_OPSLIMIT_MAX
        || mem_limit_bytes > PWHASH_MEMLIMIT_MAX
    {
        return Err(CryptoError::PwhashParameters);
    }

    // libsodium derives the memory cost with a floor division by 1024; anything
    // that does not fit a u32 cannot be expressed as Argon2 blocks.
    let m_cost =
        u32::try_from(mem_limit_bytes / 1024).map_err(|_| CryptoError::PwhashParameters)?;
    let t_cost = u32::try_from(ops_limit).map_err(|_| CryptoError::PwhashParameters)?;
    let params = Params::new(m_cost, t_cost, PWHASH_PARALLELISM, Some(output_len))
        .map_err(|_| CryptoError::PwhashParameters)?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);

    let mut out = Zeroizing::new(vec![0_u8; output_len]);
    argon2
        .hash_password_into(password, salt, out.as_mut_slice())
        .map_err(|_| CryptoError::PwhashDerivation)?;
    Ok(out)
}
