//! `randombytes_buf` equivalent.
//!
//! INV-25 keeps the portable FSCP surface I/O-free and `tools/check-fscp-purity.mjs`
//! rejects entropy crates inside it, so this crate never reaches the OS: the host
//! supplies its CSPRNG through [`SecureRandom`]. The adapter that backs it with the
//! platform entropy source lives outside the purity set (`fscp-mobile-ffi`), which
//! keeps a single RNG source per platform and no `rand` in the graph.

use zeroize::Zeroizing;

use crate::error::CryptoError;

/// Host-supplied cryptographically secure random source (libsodium `randombytes_*`).
pub trait SecureRandom {
    /// Fill `dst` with random bytes, or fail as [`CryptoError::RandomSource`].
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError>;
}

impl<F> SecureRandom for F
where
    F: FnMut(&mut [u8]) -> Result<(), CryptoError>,
{
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        self(dst)
    }
}

/// libsodium `randombytes_buf`: `len` fresh random bytes, zeroized on drop.
///
/// # Errors
///
/// [`CryptoError::RandomSource`] when the host source fails.
pub fn randombytes_buf<R>(random: &mut R, len: usize) -> Result<Zeroizing<Vec<u8>>, CryptoError>
where
    R: SecureRandom + ?Sized,
{
    let mut out = Zeroizing::new(vec![0_u8; len]);
    fill_random(random, out.as_mut_slice())?;
    Ok(out)
}

/// Fill an existing buffer from the host source.
///
/// # Errors
///
/// [`CryptoError::RandomSource`] when the host source fails.
pub fn fill_random<R>(random: &mut R, dst: &mut [u8]) -> Result<(), CryptoError>
where
    R: SecureRandom + ?Sized,
{
    random.fill_bytes(dst)
}

/// Fixed-size draw used for keys, nonces and salts.
///
/// # Errors
///
/// [`CryptoError::RandomSource`] when the host source fails.
pub fn random_bytes<const N: usize, R>(random: &mut R) -> Result<[u8; N], CryptoError>
where
    R: SecureRandom + ?Sized,
{
    let mut out = [0_u8; N];
    fill_random(random, &mut out)?;
    Ok(out)
}
