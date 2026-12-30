//! Directional session set for one peer (`fscp_v2.md` §5.4, D31/D36).
//!
//! Simultaneous initiation produces two independent directed sessions, both
//! stored by `sessionId`. Before both are known, outgoing messages use the
//! session this device initiated; afterwards the preferred outgoing session is
//! the ready session with the lexicographically smallest `sessionId`.
//!
//! A duplicate handshake with an already stored `sessionId` is idempotent: the
//! existing state is kept as-is (D31).
//!
//! `sessionId` is the storage key; `initiatorDeviceUuid` and both epochs stay in
//! [`FscpV2SessionState`] and never travel in the ratchet header.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::v2::pqxdh::PqxdhSessionContext;
use crate::v2::session::{FscpV2SessionRole, FscpV2SessionState};

/// The directed sessions of one peer pair.
#[derive(Debug, Default)]
pub struct FscpV2PeerSessions {
    sessions: BTreeMap<String, FscpV2SessionState>,
}

impl FscpV2PeerSessions {
    /// Empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Store a directed session.
    ///
    /// Returns `true` when it was inserted and `false` when the `sessionId` was
    /// already known — a duplicate handshake keeps the existing state (D31).
    pub fn insert(&mut self, session: FscpV2SessionState) -> bool {
        let session_id = session.session_id().to_string();
        if self.sessions.contains_key(&session_id) {
            return false;
        }
        self.sessions.insert(session_id, session);
        true
    }

    /// Session by `sessionId`.
    #[must_use]
    pub fn get(&self, session_id: &str) -> Option<&FscpV2SessionState> {
        self.sessions.get(session_id)
    }

    /// Mutable session by `sessionId` (send/receive/compromise transitions).
    pub fn get_mut(&mut self, session_id: &str) -> Option<&mut FscpV2SessionState> {
        self.sessions.get_mut(session_id)
    }

    /// Remove a session (revoke/identity reset).
    pub fn remove(&mut self, session_id: &str) -> Option<FscpV2SessionState> {
        self.sessions.remove(session_id)
    }

    /// Number of known directed sessions (0, 1 or 2 for a peer pair).
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Whether no directed session is known.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// `sessionId`s in lexicographic order.
    #[must_use]
    pub fn session_ids(&self) -> Vec<&str> {
        self.sessions.keys().map(String::as_str).collect()
    }

    /// The session this device initiated and can still send on, if any.
    ///
    /// A `compromised_local` initiator session is skipped: after a re-handshake
    /// the paused session stays stored for decrypt only, so callers must not
    /// pick it as the outgoing session.
    #[must_use]
    pub fn own_initiated_session_id(&self) -> Option<&str> {
        self.sessions
            .values()
            .filter(|session| session.role() == FscpV2SessionRole::Initiator)
            .find(|session| session.can_send())
            .map(FscpV2SessionState::session_id)
    }

    /// Preferred outgoing session.
    ///
    /// Until both directed sessions are known, outgoing uses the own-initiated
    /// session; afterwards it is the ready session with the smallest
    /// `sessionId`. `None` when no session can send (none, or only
    /// `compromised_local`).
    #[must_use]
    pub fn preferred_outgoing_session_id(&self) -> Option<&str> {
        // `BTreeMap` iterates in `sessionId` order, so the first ready entry is
        // the lexicographic minimum; with a single own-initiated session it is
        // also the D31 "own session until both are known" choice.
        self.sessions
            .values()
            .filter(|session| session.can_send())
            .map(FscpV2SessionState::session_id)
            .next()
    }

    /// Both D36 contexts (initiator device + both epochs), in `sessionId` order.
    #[must_use]
    pub fn contexts(&self) -> Vec<&PqxdhSessionContext> {
        self.sessions
            .values()
            .map(FscpV2SessionState::context)
            .collect()
    }

    /// Sessions whose initiator is `initiator_device_uuid`.
    #[must_use]
    pub fn session_ids_by_initiator(&self, initiator_device_uuid: Uuid) -> Vec<&str> {
        self.sessions
            .values()
            .filter(|session| session.initiator_device_uuid() == initiator_device_uuid)
            .map(FscpV2SessionState::session_id)
            .collect()
    }
}
