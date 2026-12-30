//! FCS-2 Double Ratchet KDFs (`fscp_v2.md` §5.1).
//!
//! ```text
//! KDF_RK(RK, dh_out) = HKDF-SHA-256(salt = RK, IKM = dh_out,
//!                                   info = "flora.fscp.v2.ratchet", L = 64)
//! KDF_CK(CK)         = (HMAC-SHA-256(CK, 0x01), HMAC-SHA-256(CK, 0x02))
//! ```

use hkdf::Hkdf;
use hkdf::hmac::{Hmac, Mac as _};
use sha2::Sha256;
use zeroize::Zeroizing;

use super::error::V2CryptoError;

/// Ratchet root/chain KDF domain (`fscp_v2.md` §8).
pub const RATCHET_KDF_DOMAIN: &str = "flora.fscp.v2.ratchet";
/// Root key length.
pub const ROOT_KEY_BYTES: usize = 32;
/// Chain key length.
pub const CHAIN_KEY_BYTES: usize = 32;
/// Per-message ratchet key length.
pub const MESSAGE_KEY_BYTES: usize = 32;

/// Double Ratchet root key; zeroized on drop and redacted in `Debug`.
#[derive(Clone)]
pub struct RootKey(Zeroizing<[u8; ROOT_KEY_BYTES]>);

impl RootKey {
    /// Wrap existing root key bytes (restored state or test vector).
    #[must_use]
    pub fn from_bytes(bytes: [u8; ROOT_KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Raw root key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; ROOT_KEY_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for RootKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("RootKey(<redacted>)")
    }
}

/// Double Ratchet chain key; zeroized on drop and redacted in `Debug`.
#[derive(Clone)]
pub struct ChainKey(Zeroizing<[u8; CHAIN_KEY_BYTES]>);

impl ChainKey {
    /// Wrap existing chain key bytes (restored state or test vector).
    #[must_use]
    pub fn from_bytes(bytes: [u8; CHAIN_KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Raw chain key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; CHAIN_KEY_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for ChainKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("ChainKey(<redacted>)")
    }
}

/// Per-message ratchet key; zeroized on drop and redacted in `Debug`.
#[derive(Clone)]
pub struct MessageKey(Zeroizing<[u8; MESSAGE_KEY_BYTES]>);

impl MessageKey {
    /// Wrap existing message key bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; MESSAGE_KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Raw message key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; MESSAGE_KEY_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for MessageKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("MessageKey(<redacted>)")
    }
}

/// `KDF_RK`: derive the next root key and a chain key from a DH output.
///
/// The classical DH output is expected to come from
/// [`super::x25519::diffie_hellman`], which already rejects the all-zero
/// low-order result.
///
/// # Errors
///
/// [`V2CryptoError::KdfExpand`] if HKDF cannot produce 64 bytes (never for
/// SHA-256).
pub fn kdf_rk(
    root_key: &RootKey,
    dh_out: &[u8; super::x25519::X25519_SHARED_SECRET_BYTES],
) -> Result<(RootKey, ChainKey), V2CryptoError> {
    let hkdf = Hkdf::<Sha256>::new(Some(root_key.as_bytes()), dh_out);
    let mut okm = Zeroizing::new([0_u8; ROOT_KEY_BYTES + CHAIN_KEY_BYTES]);
    hkdf.expand(RATCHET_KDF_DOMAIN.as_bytes(), &mut okm[..])
        .map_err(|_| V2CryptoError::KdfExpand)?;

    let mut root = [0_u8; ROOT_KEY_BYTES];
    root.copy_from_slice(&okm[..ROOT_KEY_BYTES]);
    let mut chain = [0_u8; CHAIN_KEY_BYTES];
    chain.copy_from_slice(&okm[ROOT_KEY_BYTES..]);
    Ok((RootKey::from_bytes(root), ChainKey::from_bytes(chain)))
}

/// `KDF_CK`: derive one message key and the next chain key.
///
/// # Errors
///
/// [`V2CryptoError::HmacKey`] is defensive: HMAC-SHA-256 accepts any key
/// length, so a 32-byte chain key never fails.
pub fn kdf_ck(chain_key: &ChainKey) -> Result<(MessageKey, ChainKey), V2CryptoError> {
    let message_key = hmac_sha256(chain_key.as_bytes(), &[0x01])?;
    let next_chain_key = hmac_sha256(chain_key.as_bytes(), &[0x02])?;
    Ok((
        MessageKey::from_bytes(message_key),
        ChainKey::from_bytes(next_chain_key),
    ))
}

fn hmac_sha256(
    key: &[u8; CHAIN_KEY_BYTES],
    data: &[u8],
) -> Result<[u8; MESSAGE_KEY_BYTES], V2CryptoError> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|_| V2CryptoError::HmacKey)?;
    mac.update(data);
    let mut out = [0_u8; MESSAGE_KEY_BYTES];
    out.copy_from_slice(&mac.finalize().into_bytes());
    Ok(out)
}
