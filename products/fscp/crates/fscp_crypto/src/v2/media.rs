//! FCS-2 media v2 chunk AEAD wrapper (`fscp_v2.md` §11).
//!
//! Framing comes from `fscp_core::v2::media`; the chunk construction is
//! [`super::secretstream`]. The per-file key and 24-byte header are caller
//! supplied (RNG injected); this module never generates them.

use fscp_core::v2::media::{media_chunk_lengths_v2, media_stream_length_v2};

use super::error::V2CryptoError;
use super::secretstream::{
    SECRETSTREAM_ABYTES, SECRETSTREAM_HEADER_BYTES, SECRETSTREAM_KEY_BYTES, SECRETSTREAM_TAG_FINAL,
    SECRETSTREAM_TAG_MESSAGE, SECRETSTREAM_TAG_PUSH, SecretstreamStateV2,
};

/// Encrypt a whole §11 media stream: `header ‖ chunk…`, final chunk `TAG_FINAL`.
///
/// # Errors
///
/// [`V2CryptoError::Length`] for a length overflow;
/// [`V2CryptoError::SecretStream`] for a state failure.
pub fn encrypt_media_stream_v2(
    key: &[u8; SECRETSTREAM_KEY_BYTES],
    header: &[u8; SECRETSTREAM_HEADER_BYTES],
    plaintext: &[u8],
) -> Result<Vec<u8>, V2CryptoError> {
    let lengths = media_chunk_lengths_v2(plaintext.len());
    let total = media_stream_length_v2(plaintext.len()).map_err(|_| V2CryptoError::Length {
        context: "media stream",
        expected: usize::MAX,
        actual: plaintext.len(),
    })?;
    let mut state = SecretstreamStateV2::init(key, header);
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(header);
    let mut offset = 0;
    for (index, length) in lengths.iter().enumerate() {
        let final_chunk = index + 1 == lengths.len();
        let chunk = state.push_chunk(
            &plaintext[offset..offset + length],
            if final_chunk {
                SECRETSTREAM_TAG_FINAL
            } else {
                SECRETSTREAM_TAG_MESSAGE
            },
            b"",
        )?;
        out.extend_from_slice(&chunk);
        offset += length;
    }
    Ok(out)
}

/// Decrypt a §11 media stream for a declared plaintext `size`.
///
/// Chunk boundaries follow the §11 rule (64 KiB chunks, short final chunk), so
/// `size` and the stream length must agree; the final tag is mandatory and
/// non-final chunks must carry `TAG_MESSAGE`.
///
/// # Errors
///
/// [`V2CryptoError::Length`] for a size/stream mismatch;
/// [`V2CryptoError::SecretStream`] for a wrong tag or failed authentication.
pub fn decrypt_media_stream_v2(
    key: &[u8; SECRETSTREAM_KEY_BYTES],
    stream: &[u8],
    size: usize,
) -> Result<Vec<u8>, V2CryptoError> {
    let expected = media_stream_length_v2(size).map_err(|_| V2CryptoError::Length {
        context: "media stream",
        expected: usize::MAX,
        actual: size,
    })?;
    if stream.len() != expected || stream.len() < SECRETSTREAM_HEADER_BYTES {
        return Err(V2CryptoError::Length {
            context: "media stream",
            expected,
            actual: stream.len(),
        });
    }
    let mut header = [0_u8; SECRETSTREAM_HEADER_BYTES];
    header.copy_from_slice(&stream[..SECRETSTREAM_HEADER_BYTES]);
    let mut state = SecretstreamStateV2::init(key, &header);
    let lengths = media_chunk_lengths_v2(size);
    let mut offset = SECRETSTREAM_HEADER_BYTES;
    let mut out = Vec::with_capacity(size);
    for (index, length) in lengths.iter().enumerate() {
        let end = offset + length + SECRETSTREAM_ABYTES;
        if end > stream.len() {
            return Err(V2CryptoError::Length {
                context: "media chunk",
                expected: length + SECRETSTREAM_ABYTES,
                actual: stream.len() - offset,
            });
        }
        let (message, tag) = state.pull_chunk(&stream[offset..end], b"")?;
        let final_chunk = index + 1 == lengths.len();
        if final_chunk && tag != SECRETSTREAM_TAG_FINAL {
            return Err(V2CryptoError::SecretStream(
                "final media chunk must carry TAG_FINAL",
            ));
        }
        if !final_chunk && tag != SECRETSTREAM_TAG_MESSAGE && tag != SECRETSTREAM_TAG_PUSH {
            return Err(V2CryptoError::SecretStream(
                "non-final media chunk must carry TAG_MESSAGE or TAG_PUSH",
            ));
        }
        out.extend_from_slice(&message);
        offset = end;
    }
    if out.len() != size || offset != stream.len() {
        return Err(V2CryptoError::Length {
            context: "media plaintext",
            expected: size,
            actual: out.len(),
        });
    }
    Ok(out)
}
