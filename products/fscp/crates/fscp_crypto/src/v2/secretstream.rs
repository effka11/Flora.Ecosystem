//! libsodium `crypto_secretstream_xchacha20poly1305` for FCS-2 media
//! (`fscp_v2.md` §2, §11).
//!
//! Byte-exact port of libsodium's construction:
//!
//! - header 24 B = HChaCha20 input 16 B ‖ inonce 8 B;
//! - state key = `HChaCha20(key, header[0..16])`, 4-byte LE counter starts at 1;
//! - per chunk with `nonce = counter_le4 ‖ inonce`: ChaCha20 block 0 →
//!   Poly1305 key, block 1 → encrypted service-byte block (64 B), blocks 2.. →
//!   message keystream;
//! - MAC input `ad ‖ pad16(ad) ‖ encryptedBlock64 ‖ ciphertext ‖ pad(m % 16) ‖
//!   le64(adLen) ‖ le64(64 + m)`; stored chunk is `serviceByte ‖ ciphertext ‖
//!   tag16`;
//! - after each chunk `inonce ^= tag[0..8]`, counter += 1.
//!
//! The primitives are implemented here because the workspace intentionally
//! pins `chacha20poly1305` without exposing raw ChaCha20/Poly1305 and no new
//! dependency is allowed; `tools/fscp_harness` cross-checks these bytes against
//! libsodium both directions and the goldens pin them.

use zeroize::Zeroizing;

use super::error::V2CryptoError;

/// Secretstream key length.
pub const SECRETSTREAM_KEY_BYTES: usize = 32;
/// Secretstream header length.
pub const SECRETSTREAM_HEADER_BYTES: usize = 24;
/// Poly1305 tag length.
pub const SECRETSTREAM_TAG_BYTES: usize = 16;
/// Per-chunk overhead (tag + service byte).
pub const SECRETSTREAM_ABYTES: usize = 17;
/// `TAG_MESSAGE`: an intermediate chunk.
pub const SECRETSTREAM_TAG_MESSAGE: u8 = 0x00;
/// `TAG_PUSH`: requests a key flush; unused by media.
pub const SECRETSTREAM_TAG_PUSH: u8 = 0x01;
/// `TAG_REKEY`: requests a rekey; unused by media.
pub const SECRETSTREAM_TAG_REKEY: u8 = 0x02;
/// `TAG_FINAL`: the last chunk of a stream.
pub const SECRETSTREAM_TAG_FINAL: u8 = 0x03;

const SIGMA: [u32; 4] = [0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574];
const POLY_MASK: u32 = 0x03ff_ffff;

fn word_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn quarter_round(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(12);
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(7);
}

fn double_round(state: &mut [u32; 16]) {
    quarter_round(state, 0, 4, 8, 12);
    quarter_round(state, 1, 5, 9, 13);
    quarter_round(state, 2, 6, 10, 14);
    quarter_round(state, 3, 7, 11, 15);
    quarter_round(state, 0, 5, 10, 15);
    quarter_round(state, 1, 6, 11, 12);
    quarter_round(state, 2, 7, 8, 13);
    quarter_round(state, 3, 4, 9, 14);
}

fn chacha20_block(key: &[u8; SECRETSTREAM_KEY_BYTES], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut state = [0_u32; 16];
    state[..4].copy_from_slice(&SIGMA);
    for index in 0..8 {
        state[4 + index] = word_le(key, index * 4);
    }
    state[12] = counter;
    for index in 0..3 {
        state[13 + index] = word_le(nonce, index * 4);
    }
    let initial = state;
    for _ in 0..10 {
        double_round(&mut state);
    }
    let mut out = [0_u8; 64];
    for index in 0..16 {
        let word = state[index].wrapping_add(initial[index]);
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn hchacha20(key: &[u8; SECRETSTREAM_KEY_BYTES], input: &[u8; 16]) -> [u8; 32] {
    let mut state = [0_u32; 16];
    state[..4].copy_from_slice(&SIGMA);
    for index in 0..8 {
        state[4 + index] = word_le(key, index * 4);
    }
    for index in 0..4 {
        state[12 + index] = word_le(input, index * 4);
    }
    for _ in 0..10 {
        double_round(&mut state);
    }
    let mut out = [0_u8; 32];
    for (target, source) in [0_usize, 1, 2, 3, 12, 13, 14, 15].into_iter().enumerate() {
        out[target * 4..target * 4 + 4].copy_from_slice(&state[source].to_le_bytes());
    }
    out
}

fn xor_keystream(data: &mut [u8], key: &[u8; 32], counter: u32, nonce: &[u8; 12]) {
    let mut offset = 0;
    let mut block_counter = counter;
    while offset < data.len() {
        let block = chacha20_block(key, block_counter, nonce);
        let take = (data.len() - offset).min(64);
        for index in 0..take {
            data[offset + index] ^= block[index];
        }
        offset += take;
        block_counter = block_counter.wrapping_add(1);
    }
}

fn poly1305_mac(key: &[u8; 32], message: &[u8]) -> [u8; SECRETSTREAM_TAG_BYTES] {
    let t0 = word_le(key, 0);
    let t1 = word_le(key, 4);
    let t2 = word_le(key, 8);
    let t3 = word_le(key, 12);
    let r0 = t0 & POLY_MASK;
    let r1 = ((t0 >> 26) | (t1 << 6)) & 0x03ff_ff03;
    let r2 = ((t1 >> 20) | (t2 << 12)) & 0x03ff_c0ff;
    let r3 = ((t2 >> 14) | (t3 << 18)) & 0x03f0_3fff;
    let r4 = (t3 >> 8) & 0x000f_ffff;
    let s1 = r1 * 5;
    let s2 = r2 * 5;
    let s3 = r3 * 5;
    let s4 = r4 * 5;
    let pad0 = word_le(key, 16);
    let pad1 = word_le(key, 20);
    let pad2 = word_le(key, 24);
    let pad3 = word_le(key, 28);

    let mut h0 = 0_u32;
    let mut h1 = 0_u32;
    let mut h2 = 0_u32;
    let mut h3 = 0_u32;
    let mut h4 = 0_u32;
    let mut offset = 0;
    while offset < message.len() {
        let take = (message.len() - offset).min(16);
        let mut block = [0_u8; 16];
        block[..take].copy_from_slice(&message[offset..offset + take]);
        let hibit = if take == 16 {
            1_u32 << 24
        } else {
            block[take] = 1;
            0
        };
        let m0 = word_le(&block, 0);
        let m1 = word_le(&block, 4);
        let m2 = word_le(&block, 8);
        let m3 = word_le(&block, 12);
        h0 += m0 & POLY_MASK;
        h1 += ((m0 >> 26) | (m1 << 6)) & POLY_MASK;
        h2 += ((m1 >> 20) | (m2 << 12)) & POLY_MASK;
        h3 += ((m2 >> 14) | (m3 << 18)) & POLY_MASK;
        h4 += (m3 >> 8) | hibit;

        let d0 = u64::from(h0) * u64::from(r0)
            + u64::from(h1) * u64::from(s4)
            + u64::from(h2) * u64::from(s3)
            + u64::from(h3) * u64::from(s2)
            + u64::from(h4) * u64::from(s1);
        let d1 = u64::from(h0) * u64::from(r1)
            + u64::from(h1) * u64::from(r0)
            + u64::from(h2) * u64::from(s4)
            + u64::from(h3) * u64::from(s3)
            + u64::from(h4) * u64::from(s2);
        let d2 = u64::from(h0) * u64::from(r2)
            + u64::from(h1) * u64::from(r1)
            + u64::from(h2) * u64::from(r0)
            + u64::from(h3) * u64::from(s4)
            + u64::from(h4) * u64::from(s3);
        let d3 = u64::from(h0) * u64::from(r3)
            + u64::from(h1) * u64::from(r2)
            + u64::from(h2) * u64::from(r1)
            + u64::from(h3) * u64::from(r0)
            + u64::from(h4) * u64::from(s4);
        let d4 = u64::from(h0) * u64::from(r4)
            + u64::from(h1) * u64::from(r3)
            + u64::from(h2) * u64::from(r2)
            + u64::from(h3) * u64::from(r1)
            + u64::from(h4) * u64::from(r0);

        let mut carry = (d0 >> 26) as u32;
        h0 = (d0 as u32) & POLY_MASK;
        let d1 = d1 + u64::from(carry);
        carry = (d1 >> 26) as u32;
        h1 = (d1 as u32) & POLY_MASK;
        let d2 = d2 + u64::from(carry);
        carry = (d2 >> 26) as u32;
        h2 = (d2 as u32) & POLY_MASK;
        let d3 = d3 + u64::from(carry);
        carry = (d3 >> 26) as u32;
        h3 = (d3 as u32) & POLY_MASK;
        let d4 = d4 + u64::from(carry);
        carry = (d4 >> 26) as u32;
        h4 = (d4 as u32) & POLY_MASK;
        h0 += carry * 5;
        carry = h0 >> 26;
        h0 &= POLY_MASK;
        h1 += carry;
        offset += 16;
    }

    let mut carry = h1 >> 26;
    h1 &= POLY_MASK;
    h2 += carry;
    carry = h2 >> 26;
    h2 &= POLY_MASK;
    h3 += carry;
    carry = h3 >> 26;
    h3 &= POLY_MASK;
    h4 += carry;
    carry = h4 >> 26;
    h4 &= POLY_MASK;
    h0 += carry * 5;
    carry = h0 >> 26;
    h0 &= POLY_MASK;
    h1 += carry;

    let g0_full = h0 + 5;
    let c = g0_full >> 26;
    let g0 = g0_full & POLY_MASK;
    let g1_full = h1 + c;
    let c = g1_full >> 26;
    let g1 = g1_full & POLY_MASK;
    let g2_full = h2 + c;
    let c = g2_full >> 26;
    let g2 = g2_full & POLY_MASK;
    let g3_full = h3 + c;
    let c = g3_full >> 26;
    let g3 = g3_full & POLY_MASK;
    let g4_full = h4.wrapping_add(c).wrapping_sub(1 << 26);
    let mask = (g4_full >> 31).wrapping_sub(1);
    let g0 = g0 & mask;
    let g1 = g1 & mask;
    let g2 = g2 & mask;
    let g3 = g3 & mask;
    let g4 = g4_full & mask;
    let inverse = !mask;
    let h0 = (h0 & inverse) | g0;
    let h1 = (h1 & inverse) | g1;
    let h2 = (h2 & inverse) | g2;
    let h3 = (h3 & inverse) | g3;
    let h4 = (h4 & inverse) | g4;

    let w0 = h0 | (h1 << 26);
    let w1 = (h1 >> 6) | (h2 << 20);
    let w2 = (h2 >> 12) | (h3 << 14);
    let w3 = (h3 >> 18) | (h4 << 8);

    let mut sum = u64::from(w0) + u64::from(pad0);
    let out0 = sum as u32;
    sum = u64::from(w1) + u64::from(pad1) + (sum >> 32);
    let out1 = sum as u32;
    sum = u64::from(w2) + u64::from(pad2) + (sum >> 32);
    let out2 = sum as u32;
    sum = u64::from(w3) + u64::from(pad3) + (sum >> 32);
    let out3 = sum as u32;

    let mut tag = [0_u8; SECRETSTREAM_TAG_BYTES];
    tag[..4].copy_from_slice(&out0.to_le_bytes());
    tag[4..8].copy_from_slice(&out1.to_le_bytes());
    tag[8..12].copy_from_slice(&out2.to_le_bytes());
    tag[12..].copy_from_slice(&out3.to_le_bytes());
    tag
}

fn pad16(buffer: &mut Vec<u8>, length: usize) {
    let padding = (16 - (length % 16)) % 16;
    buffer.extend(std::iter::repeat_n(0_u8, padding));
}

fn pad_mod16(buffer: &mut Vec<u8>, length: usize) {
    // libsodium pads the ciphertext with `mlen % 16` bytes, not to a block
    // boundary (the upstream source keeps that expression).
    buffer.extend(std::iter::repeat_n(0_u8, length % 16));
}

fn mac_input(ad: &[u8], encrypted_block: &[u8; 64], ciphertext: &[u8]) -> Vec<u8> {
    let mut buffer = Vec::with_capacity(ad.len() + 16 + 64 + ciphertext.len() + 32);
    buffer.extend_from_slice(ad);
    pad16(&mut buffer, ad.len());
    buffer.extend_from_slice(encrypted_block);
    buffer.extend_from_slice(ciphertext);
    pad_mod16(&mut buffer, ciphertext.len());
    buffer.extend_from_slice(&(ad.len() as u64).to_le_bytes());
    buffer.extend_from_slice(&(64 + ciphertext.len() as u64).to_le_bytes());
    buffer
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

/// Secretstream state: subkey, 8-byte inonce and 4-byte LE counter (starts at 1).
#[derive(Clone)]
pub struct SecretstreamStateV2 {
    key: Zeroizing<[u8; SECRETSTREAM_KEY_BYTES]>,
    inonce: [u8; 8],
    counter: u32,
}

impl SecretstreamStateV2 {
    /// `init_push`/`init_pull`: derive the subkey and inonce from the header.
    #[must_use]
    pub fn init(
        key: &[u8; SECRETSTREAM_KEY_BYTES],
        header: &[u8; SECRETSTREAM_HEADER_BYTES],
    ) -> Self {
        let mut input = [0_u8; 16];
        input.copy_from_slice(&header[..16]);
        let subkey = hchacha20(key, &input);
        let mut inonce = [0_u8; 8];
        inonce.copy_from_slice(&header[16..]);
        Self {
            key: Zeroizing::new(subkey),
            inonce,
            counter: 1,
        }
    }

    fn nonce(&self) -> [u8; 12] {
        let mut nonce = [0_u8; 12];
        nonce[..4].copy_from_slice(&self.counter.to_le_bytes());
        nonce[4..].copy_from_slice(&self.inonce);
        nonce
    }

    fn advance(&mut self, mac: &[u8; SECRETSTREAM_TAG_BYTES]) {
        for (inonce, tag_byte) in self.inonce.iter_mut().zip(&mac[..8]) {
            *inonce ^= tag_byte;
        }
        self.counter = self.counter.wrapping_add(1);
    }

    /// Encrypt one chunk: `serviceByte ‖ ciphertext ‖ tag`.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::SecretStream`] for an unknown tag, `TAG_REKEY` or a
    /// counter exhaustion.
    pub fn push_chunk(
        &mut self,
        message: &[u8],
        tag: u8,
        ad: &[u8],
    ) -> Result<Vec<u8>, V2CryptoError> {
        if tag > SECRETSTREAM_TAG_FINAL || tag == SECRETSTREAM_TAG_REKEY {
            return Err(V2CryptoError::SecretStream(
                "tag is not used by the media stream",
            ));
        }
        let nonce = self.nonce();
        let block0 = chacha20_block(&self.key, 0, &nonce);
        let mut poly_key = [0_u8; 32];
        poly_key.copy_from_slice(&block0[..32]);
        let tag_keystream = chacha20_block(&self.key, 1, &nonce);
        let mut encrypted_block = [0_u8; 64];
        encrypted_block[0] = tag ^ tag_keystream[0];
        encrypted_block[1..].copy_from_slice(&tag_keystream[1..]);
        let mut ciphertext = message.to_vec();
        xor_keystream(&mut ciphertext, &self.key, 2, &nonce);
        let mac = poly1305_mac(&poly_key, &mac_input(ad, &encrypted_block, &ciphertext));
        let service_byte = encrypted_block[0];
        self.advance(&mac);
        if self.counter == 0 {
            return Err(V2CryptoError::SecretStream("counter exhausted"));
        }
        let mut out = Vec::with_capacity(ciphertext.len() + SECRETSTREAM_ABYTES);
        out.push(service_byte);
        out.extend_from_slice(&ciphertext);
        out.extend_from_slice(&mac);
        Ok(out)
    }

    /// Decrypt one chunk and return `(message, tag)`.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::Length`] for a chunk shorter than 17 bytes;
    /// [`V2CryptoError::SecretStream`] when authentication fails.
    pub fn pull_chunk(&mut self, chunk: &[u8], ad: &[u8]) -> Result<(Vec<u8>, u8), V2CryptoError> {
        if chunk.len() < SECRETSTREAM_ABYTES {
            return Err(V2CryptoError::Length {
                context: "secretstream chunk",
                expected: SECRETSTREAM_ABYTES,
                actual: chunk.len(),
            });
        }
        let nonce = self.nonce();
        let block0 = chacha20_block(&self.key, 0, &nonce);
        let mut poly_key = [0_u8; 32];
        poly_key.copy_from_slice(&block0[..32]);
        let tag_keystream = chacha20_block(&self.key, 1, &nonce);
        let service_byte = chunk[0];
        let ciphertext = &chunk[1..chunk.len() - SECRETSTREAM_TAG_BYTES];
        let stored_mac = &chunk[chunk.len() - SECRETSTREAM_TAG_BYTES..];
        let mut encrypted_block = [0_u8; 64];
        encrypted_block[0] = service_byte;
        encrypted_block[1..].copy_from_slice(&tag_keystream[1..]);
        let mac = poly1305_mac(&poly_key, &mac_input(ad, &encrypted_block, ciphertext));
        if !constant_time_eq(&mac, stored_mac) {
            return Err(V2CryptoError::SecretStream("chunk authentication failed"));
        }
        let tag = service_byte ^ tag_keystream[0];
        let mut message = ciphertext.to_vec();
        xor_keystream(&mut message, &self.key, 2, &nonce);
        self.advance(&mac);
        Ok((message, tag))
    }
}

#[cfg(test)]
mod tests {
    use super::poly1305_mac;

    #[test]
    fn poly1305_rfc8439_vector() {
        let key: [u8; 32] = [
            0x85, 0xd6, 0xbe, 0x78, 0x57, 0x55, 0x6d, 0x33, 0x7f, 0x44, 0x52, 0xfe, 0x42, 0xd5,
            0x06, 0xa8, 0x01, 0x03, 0x80, 0x8a, 0xfb, 0x0d, 0xb2, 0xfd, 0x4a, 0xbf, 0xf6, 0xaf,
            0x41, 0x49, 0xf5, 0x1b,
        ];
        let tag = poly1305_mac(&key, b"Cryptographic Forum Research Group");
        assert_eq!(
            tag,
            [
                0xa8, 0x06, 0x1d, 0xc1, 0x30, 0x51, 0x36, 0xc6, 0xc2, 0x2b, 0x8b, 0xaf, 0x0c, 0x01,
                0x27, 0xa9,
            ]
        );
    }
}
