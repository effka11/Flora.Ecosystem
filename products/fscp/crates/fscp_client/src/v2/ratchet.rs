//! Double Ratchet core (`fscp_v2.md` §5).
//!
//! State machine only: root/chain KDFs come from [`fscp_crypto::v2::kdf`],
//! X25519 from [`fscp_crypto::v2::x25519`]. The module is I/O-free; a fresh
//! ratchet keypair is drawn from the injected [`SecureRandom`] only when a
//! local DH ratchet step is required.
//!
//! Limits are the normative `fscp_v2.md` §5.3 values: at most
//! [`FSCP_V2_MAX_SKIPPED_KEYS`] retained skipped keys per session and at most
//! [`FSCP_V2_MAX_RATCHET_JUMP`] messages in one forward jump. Exceeding either
//! returns [`RatchetError::RatchetLimitExceeded`] without advancing the state.
//!
//! Duplicates and stale positions are classified before any key derivation:
//! an already consumed `(dhPublic, n)` is [`RatchetMessageClass::Duplicate`], and
//! an unknown `dhPublic` whose `pn < recv_n` is a superseded remote ratchet key
//! replay, also [`RatchetMessageClass::Duplicate`].
//! [`RatchetState::receive_message_key`] rejects both without touching the state.

use std::collections::BTreeMap;

use fscp_core::v2::encode_base64url_v2;
use fscp_crypto::v2::{
    ChainKey, MessageKey, RootKey, SecureRandom, X25519Keypair, X25519PublicKey, X25519SecretKey,
    diffie_hellman, kdf_ck, kdf_rk,
};

use crate::v2::error::RatchetError;

/// Maximum skipped message keys retained per session (`fscp_v2.md` §5.3).
pub const FSCP_V2_MAX_SKIPPED_KEYS: usize = 512;
/// Maximum forward jump in one chain (`fscp_v2.md` §5.3).
pub const FSCP_V2_MAX_RATCHET_JUMP: u32 = 512;

/// `(dhPublic, n)` of a skipped message key.
type SkippedKeyId = ([u8; 32], u32);

/// `(n, message key)` pairs pending in the skipped-key map.
type SkippedKeys = Vec<(u32, MessageKey)>;

/// Skipped keys plus the advanced chain and the consumed message key.
type ChainSkip = (SkippedKeys, ChainKey, MessageKey);

/// Ratchet header as it appears on the wire (`fscp_v2.md` §5.2).
///
/// `sessionId` binds the chain to the PQXDH transcript; `initiatorDeviceUuid`
/// and the epochs are deliberately absent (D31/D36): they live in session
/// state and backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatchetHeader {
    /// `sessionIdBase64Url`.
    pub session_id: String,
    /// `dhPublicBase64Url` — the sender's current ratchet public key.
    pub dh_public: X25519PublicKey,
    /// `pn` — messages in the previous sending chain.
    pub pn: u32,
    /// `n` — message number in the current sending chain.
    pub n: u32,
}

impl RatchetHeader {
    /// JSON object with the exact §5.2 field names.
    #[must_use]
    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "sessionIdBase64Url": self.session_id,
            "dhPublicBase64Url": encode_base64url_v2(self.dh_public.as_bytes()),
            "pn": self.pn,
            "n": self.n,
        })
    }
}

/// Pre-decrypt classification of an inbound header (D37).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RatchetMessageClass {
    /// The next message of the current receiving chain.
    Next,
    /// Ahead of the current chain; the gap becomes skipped keys.
    Gap,
    /// A pending out-of-order position already stored as a skipped key.
    Skipped,
    /// Already consumed, or a replay of a superseded remote ratchet key; drop
    /// idempotently, do not count a mismatch.
    Duplicate,
    /// Unknown remote DH public key whose `pn >= recv_n`: a new DH ratchet step.
    NewRatchetKey,
    /// `header.sessionId` is not this session (D31).
    UnknownSession,
}

/// Double Ratchet state for one session.
pub struct RatchetState {
    session_id: String,
    root_key: RootKey,
    sending_chain_key: Option<ChainKey>,
    receiving_chain_key: Option<ChainKey>,
    local_keypair: X25519Keypair,
    remote_public: X25519PublicKey,
    send_n: u32,
    recv_n: u32,
    previous_send_n: u32,
    skipped: BTreeMap<SkippedKeyId, MessageKey>,
}

impl RatchetState {
    /// Initiator state after §4 step 6: `DHs` is a fresh keypair, `DHr` is the
    /// responder's signed pre-key, `CKs` is derived and `CKr` is empty.
    ///
    /// # Errors
    ///
    /// [`RatchetError::Crypto`] on a low-order remote point or a KDF failure.
    pub fn initiator(
        session_id: String,
        root_key: RootKey,
        local_keypair: X25519Keypair,
        remote_public: X25519PublicKey,
    ) -> Result<Self, RatchetError> {
        let dh_out = diffie_hellman(local_keypair.secret_key(), &remote_public)?;
        let (root_key, sending_chain_key) = kdf_rk(&root_key, dh_out.as_bytes())?;
        Ok(Self {
            session_id,
            root_key,
            sending_chain_key: Some(sending_chain_key),
            receiving_chain_key: None,
            local_keypair,
            remote_public,
            send_n: 0,
            recv_n: 0,
            previous_send_n: 0,
            skipped: BTreeMap::new(),
        })
    }

    /// Responder state after §4 step 7: `DHs` is the signed pre-key keypair,
    /// `DHr` is the initiator's first `ratchetHeader.dhPublic`, `CKr` is derived
    /// and `CKs` is empty until the first reply.
    ///
    /// # Errors
    ///
    /// [`RatchetError::Crypto`] on a low-order remote point or a KDF failure.
    pub fn responder(
        session_id: String,
        root_key: RootKey,
        local_keypair: X25519Keypair,
        remote_public: X25519PublicKey,
    ) -> Result<Self, RatchetError> {
        let dh_out = diffie_hellman(local_keypair.secret_key(), &remote_public)?;
        let (root_key, receiving_chain_key) = kdf_rk(&root_key, dh_out.as_bytes())?;
        Ok(Self {
            session_id,
            root_key,
            sending_chain_key: None,
            receiving_chain_key: Some(receiving_chain_key),
            local_keypair,
            remote_public,
            send_n: 0,
            recv_n: 0,
            previous_send_n: 0,
            skipped: BTreeMap::new(),
        })
    }

    /// Classify a header before decrypt (D37); never mutates the state.
    #[must_use]
    pub fn classify(&self, header: &RatchetHeader) -> RatchetMessageClass {
        if header.session_id != self.session_id {
            return RatchetMessageClass::UnknownSession;
        }
        let id = (*header.dh_public.as_bytes(), header.n);
        if self.skipped.contains_key(&id) {
            return RatchetMessageClass::Skipped;
        }
        if header.dh_public == self.remote_public {
            return match header.n.cmp(&self.recv_n) {
                std::cmp::Ordering::Less => RatchetMessageClass::Duplicate,
                std::cmp::Ordering::Equal => RatchetMessageClass::Next,
                std::cmp::Ordering::Greater => RatchetMessageClass::Gap,
            };
        }
        // A genuine next chain has `pn >= recv_n`: `pn` counts the peer's
        // previous sending chain, which is exactly what we already received
        // (loss only makes it larger). An unknown DH key with a smaller `pn`
        // is a superseded ratchet key replayed from an old envelope (D37);
        // reject it before any key derivation or state mutation.
        if header.pn < self.recv_n {
            return RatchetMessageClass::Duplicate;
        }
        RatchetMessageClass::NewRatchetKey
    }

    /// Derive the next sending message key and its header.
    ///
    /// A responder without a sending chain performs the §4 step 7 DH ratchet
    /// first, drawing the new keypair from `rng`.
    ///
    /// # Errors
    ///
    /// [`RatchetError::SessionCompromised`] is enforced by the session wrapper;
    /// here: [`RatchetError::Crypto`], [`RatchetError::MessageNumberOverflow`].
    pub fn next_sending_message_key<R>(
        &mut self,
        rng: &mut R,
    ) -> Result<(RatchetHeader, MessageKey), RatchetError>
    where
        R: SecureRandom + ?Sized,
    {
        if self.sending_chain_key.is_none() {
            let new_keypair = X25519Keypair::generate(rng)?;
            let dh_out = diffie_hellman(new_keypair.secret_key(), &self.remote_public)?;
            let (root_key, sending_chain_key) = kdf_rk(&self.root_key, dh_out.as_bytes())?;
            self.previous_send_n = self.send_n;
            self.send_n = 0;
            self.root_key = root_key;
            self.sending_chain_key = Some(sending_chain_key);
            self.local_keypair = new_keypair;
        }

        let chain_key = self
            .sending_chain_key
            .as_ref()
            .ok_or(RatchetError::SendingChainNotReady)?;
        let (message_key, next_chain_key) = kdf_ck(chain_key)?;
        let next_send_n = self
            .send_n
            .checked_add(1)
            .ok_or(RatchetError::MessageNumberOverflow)?;
        let header = RatchetHeader {
            session_id: self.session_id.clone(),
            dh_public: self.local_keypair.public_key(),
            pn: self.previous_send_n,
            n: self.send_n,
        };
        self.send_n = next_send_n;
        self.sending_chain_key = Some(next_chain_key);
        Ok((header, message_key))
    }

    /// Resolve the message key for an inbound header.
    ///
    /// Duplicates and unknown sessions are rejected without mutating the
    /// state. A jump or skipped-key limit violation leaves the state untouched.
    ///
    /// # Errors
    ///
    /// [`RatchetError::Duplicate`], [`RatchetError::SessionIdMismatch`],
    /// [`RatchetError::RatchetLimitExceeded`],
    /// [`RatchetError::ReceivingChainNotReady`], [`RatchetError::Crypto`].
    pub fn receive_message_key<R>(
        &mut self,
        header: &RatchetHeader,
        rng: &mut R,
    ) -> Result<MessageKey, RatchetError>
    where
        R: SecureRandom + ?Sized,
    {
        match self.classify(header) {
            RatchetMessageClass::UnknownSession => Err(RatchetError::SessionIdMismatch),
            RatchetMessageClass::Duplicate => Err(RatchetError::Duplicate),
            RatchetMessageClass::Skipped => self.take_skipped(header),
            RatchetMessageClass::Next | RatchetMessageClass::Gap => {
                self.receive_from_current_chain(header.n)
            }
            RatchetMessageClass::NewRatchetKey => self.receive_new_ratchet(header, rng),
        }
    }

    /// `sessionId` this chain is bound to.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Retained skipped keys.
    #[must_use]
    pub fn skipped_key_count(&self) -> usize {
        self.skipped.len()
    }

    /// Messages sent in the current sending chain.
    #[must_use]
    pub fn send_counter(&self) -> u32 {
        self.send_n
    }

    /// Messages consumed in the current receiving chain.
    #[must_use]
    pub fn recv_counter(&self) -> u32 {
        self.recv_n
    }

    /// Messages in the previous sending chain (`pn`).
    #[must_use]
    pub fn previous_send_counter(&self) -> u32 {
        self.previous_send_n
    }

    /// Whether a sending chain exists (the responder derives one on first send).
    #[must_use]
    pub fn has_sending_chain(&self) -> bool {
        self.sending_chain_key.is_some()
    }

    /// Whether a receiving chain exists (the initiator derives one on first
    /// inbound ratchet key).
    #[must_use]
    pub fn has_receiving_chain(&self) -> bool {
        self.receiving_chain_key.is_some()
    }

    fn take_skipped(&mut self, header: &RatchetHeader) -> Result<MessageKey, RatchetError> {
        self.skipped
            .remove(&(*header.dh_public.as_bytes(), header.n))
            .ok_or(RatchetError::Duplicate)
    }

    fn receive_from_current_chain(&mut self, n: u32) -> Result<MessageKey, RatchetError> {
        let jump = n.checked_sub(self.recv_n).ok_or(RatchetError::Duplicate)?;
        if jump > FSCP_V2_MAX_RATCHET_JUMP {
            return Err(RatchetError::RatchetLimitExceeded);
        }
        let total = self
            .skipped
            .len()
            .checked_add(jump as usize)
            .ok_or(RatchetError::RatchetLimitExceeded)?;
        if total > FSCP_V2_MAX_SKIPPED_KEYS {
            return Err(RatchetError::RatchetLimitExceeded);
        }

        let chain_key = self
            .receiving_chain_key
            .as_ref()
            .ok_or(RatchetError::ReceivingChainNotReady)?;
        let (skipped, next_chain_key, message_key) = derive_skipped(chain_key, self.recv_n, jump)?;
        let next_recv_n = n
            .checked_add(1)
            .ok_or(RatchetError::MessageNumberOverflow)?;
        let remote = *self.remote_public.as_bytes();
        for (index, key) in skipped {
            self.skipped.insert((remote, index), key);
        }
        self.receiving_chain_key = Some(next_chain_key);
        self.recv_n = next_recv_n;
        Ok(message_key)
    }

    fn receive_new_ratchet<R>(
        &mut self,
        header: &RatchetHeader,
        rng: &mut R,
    ) -> Result<MessageKey, RatchetError>
    where
        R: SecureRandom + ?Sized,
    {
        let old_remaining = header.pn.saturating_sub(self.recv_n);
        if old_remaining > 0 && self.receiving_chain_key.is_none() {
            return Err(RatchetError::ReceivingChainNotReady);
        }
        if old_remaining > FSCP_V2_MAX_RATCHET_JUMP || header.n > FSCP_V2_MAX_RATCHET_JUMP {
            return Err(RatchetError::RatchetLimitExceeded);
        }
        let total = self
            .skipped
            .len()
            .checked_add(old_remaining as usize)
            .and_then(|value| value.checked_add(header.n as usize))
            .ok_or(RatchetError::RatchetLimitExceeded)?;
        if total > FSCP_V2_MAX_SKIPPED_KEYS {
            return Err(RatchetError::RatchetLimitExceeded);
        }

        // Draw the new local keypair before mutating anything: RNG failure must
        // leave the state untouched.
        let new_keypair = X25519Keypair::generate(rng)?;

        let old_skips = match &self.receiving_chain_key {
            Some(chain_key) if old_remaining > 0 => {
                derive_skipped_only(chain_key, self.recv_n, old_remaining)?
            }
            _ => Vec::new(),
        };

        let dh_receive = diffie_hellman(self.local_keypair.secret_key(), &header.dh_public)?;
        let (root_after_receive, receiving_chain_key) =
            kdf_rk(&self.root_key, dh_receive.as_bytes())?;
        let dh_send = diffie_hellman(new_keypair.secret_key(), &header.dh_public)?;
        let (root_after_send, sending_chain_key) = kdf_rk(&root_after_receive, dh_send.as_bytes())?;
        let (new_skips, next_receiving_chain_key, message_key) =
            derive_skipped(&receiving_chain_key, 0, header.n)?;
        let next_recv_n = header
            .n
            .checked_add(1)
            .ok_or(RatchetError::MessageNumberOverflow)?;

        let old_remote = *self.remote_public.as_bytes();
        for (index, key) in old_skips {
            self.skipped.insert((old_remote, index), key);
        }
        for (index, key) in new_skips {
            self.skipped
                .insert((*header.dh_public.as_bytes(), index), key);
        }

        self.previous_send_n = self.send_n;
        self.send_n = 0;
        self.recv_n = next_recv_n;
        self.root_key = root_after_send;
        self.receiving_chain_key = Some(next_receiving_chain_key);
        self.sending_chain_key = Some(sending_chain_key);
        self.local_keypair = new_keypair;
        self.remote_public = header.dh_public;
        Ok(message_key)
    }
}

/// Test-only views used by replay/state-equality assertions in `v2::tests`.
#[cfg(test)]
impl RatchetState {
    pub(crate) fn root_key_for_test(&self) -> &RootKey {
        &self.root_key
    }

    pub(crate) fn local_secret_key_for_test(&self) -> &[u8; 32] {
        self.local_keypair.secret_key().as_bytes()
    }

    pub(crate) fn local_public_key_for_test(&self) -> X25519PublicKey {
        self.local_keypair.public_key()
    }

    pub(crate) fn remote_public_key_for_test(&self) -> X25519PublicKey {
        self.remote_public
    }
}

impl core::fmt::Debug for RatchetState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RatchetState")
            .field("session_id", &self.session_id)
            .field("send_n", &self.send_n)
            .field("recv_n", &self.recv_n)
            .field("pn", &self.previous_send_n)
            .field("skipped", &self.skipped.len())
            .finish_non_exhaustive()
    }
}

/// Serializable ratchet state (`fscp_v2.md` §10.1).
///
/// Produced and consumed only by the crate-internal §10.1 JSON shape; the
/// keys are zeroized on drop by their wrappers.
pub(crate) struct RatchetStatePartsV2 {
    pub(crate) root_key: RootKey,
    pub(crate) sending_chain_key: Option<ChainKey>,
    pub(crate) receiving_chain_key: Option<ChainKey>,
    pub(crate) local_secret_key: X25519SecretKey,
    pub(crate) remote_public: X25519PublicKey,
    pub(crate) send_n: u32,
    pub(crate) recv_n: u32,
    pub(crate) previous_send_n: u32,
    pub(crate) skipped: Vec<([u8; 32], u32, MessageKey)>,
}

impl RatchetState {
    pub(crate) fn export_parts_v2(&self) -> RatchetStatePartsV2 {
        RatchetStatePartsV2 {
            root_key: self.root_key.clone(),
            sending_chain_key: self.sending_chain_key.clone(),
            receiving_chain_key: self.receiving_chain_key.clone(),
            local_secret_key: self.local_keypair.secret_key().clone(),
            remote_public: self.remote_public,
            send_n: self.send_n,
            recv_n: self.recv_n,
            previous_send_n: self.previous_send_n,
            skipped: self
                .skipped
                .iter()
                .map(|((dh_public, n), key)| (*dh_public, *n, key.clone()))
                .collect(),
        }
    }

    pub(crate) fn from_parts_v2(
        session_id: String,
        parts: RatchetStatePartsV2,
    ) -> Result<Self, RatchetError> {
        if parts.skipped.len() > FSCP_V2_MAX_SKIPPED_KEYS {
            return Err(RatchetError::RatchetLimitExceeded);
        }
        let mut skipped = BTreeMap::new();
        for (dh_public, n, key) in parts.skipped {
            if skipped.insert((dh_public, n), key).is_some() {
                return Err(RatchetError::Duplicate);
            }
        }
        Ok(Self {
            session_id,
            root_key: parts.root_key,
            sending_chain_key: parts.sending_chain_key,
            receiving_chain_key: parts.receiving_chain_key,
            local_keypair: X25519Keypair::from_secret(parts.local_secret_key),
            remote_public: parts.remote_public,
            send_n: parts.send_n,
            recv_n: parts.recv_n,
            previous_send_n: parts.previous_send_n,
            skipped,
        })
    }
}

fn derive_skipped(chain_key: &ChainKey, start: u32, count: u32) -> Result<ChainSkip, RatchetError> {
    let mut current = chain_key.clone();
    let mut skipped = Vec::with_capacity(count as usize);
    for offset in 0..count {
        let (message_key, next_chain_key) = kdf_ck(&current)?;
        skipped.push((start + offset, message_key));
        current = next_chain_key;
    }
    let (message_key, next_chain_key) = kdf_ck(&current)?;
    Ok((skipped, next_chain_key, message_key))
}

fn derive_skipped_only(
    chain_key: &ChainKey,
    start: u32,
    count: u32,
) -> Result<SkippedKeys, RatchetError> {
    let mut current = chain_key.clone();
    let mut skipped = Vec::with_capacity(count as usize);
    for offset in 0..count {
        let (message_key, next_chain_key) = kdf_ck(&current)?;
        skipped.push((start + offset, message_key));
        current = next_chain_key;
    }
    Ok(skipped)
}
