//! Token-free session state.
//!
//! `token_lifecycle.md` §1 splits the two layers: the platform owner (web shell, native core) holds
//! the access/refresh pair, while everything else — UI, domain, persisted `session.meta` — sees only
//! the session state built here. No type in this module can carry a credential.

/// Metadata of an authenticated session.
///
/// The adapter converts the wire shape into this value: `expiresAt` is parsed to epoch
/// milliseconds where the platform already parses ISO 8601 for its own needs, and
/// `requiresProfileCompletion` comes from the login response. Tokens are dropped at that boundary
/// and never reach this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct SessionMeta {
    /// Access-token expiry, milliseconds since the Unix epoch.
    pub expires_at_ms: u64,
    /// The account still has to complete its profile (`LoginResponse.requiresProfileCompletion`).
    pub requires_profile_completion: bool,
    /// Second factor is enabled for the account (`/api/auth/me`).
    pub two_factor_enabled: bool,
}

impl SessionMeta {
    /// Session metadata with only the expiry known.
    #[must_use]
    pub const fn new(expires_at_ms: u64) -> Self {
        Self {
            expires_at_ms,
            requires_profile_completion: false,
            two_factor_enabled: false,
        }
    }

    /// The same metadata with the profile-completion flag.
    #[must_use]
    pub const fn with_profile_completion(mut self, required: bool) -> Self {
        self.requires_profile_completion = required;
        self
    }

    /// The same metadata with the two-factor flag.
    #[must_use]
    pub const fn with_two_factor(mut self, enabled: bool) -> Self {
        self.two_factor_enabled = enabled;
        self
    }
}

/// What the shell, the UI and persisted state may know about the session.
///
/// External consumers must include a wildcard arm in `match` because the enum is non-exhaustive.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SessionState {
    /// No session: signed out, rejected, or the refresh was refused.
    Anonymous,
    /// The password factor was accepted; the server asked for a TOTP code.
    ///
    /// `error` is the challenge's `error` field — present when the previous code was rejected.
    TwoFactorPending {
        /// Message of the rejected code, if the challenge carried one.
        error: Option<String>,
    },
    /// Authenticated; the metadata is token-free by construction.
    Authenticated(SessionMeta),
}

impl SessionState {
    /// Whether a session is established.
    #[must_use]
    pub const fn is_authenticated(&self) -> bool {
        matches!(self, Self::Authenticated(_))
    }

    /// Metadata of an authenticated session.
    #[must_use]
    pub const fn meta(&self) -> Option<&SessionMeta> {
        match self {
            Self::Authenticated(meta) => Some(meta),
            _ => None,
        }
    }
}

/// Outcome of a refresh the platform adapter ran.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefreshResult {
    /// The server rotated the pair; the session continues with the new expiry.
    Refreshed(SessionMeta),
    /// The refresh was refused (revoked family, reuse detection, invalid session).
    Unauthorized,
    /// Network, 429 or 5xx: keep the session and retry later.
    Transient,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_builders_keep_the_flags_explicit() {
        let meta = SessionMeta::new(1_000)
            .with_profile_completion(true)
            .with_two_factor(true);
        assert_eq!(meta.expires_at_ms, 1_000);
        assert!(meta.requires_profile_completion);
        assert!(meta.two_factor_enabled);
        assert!(!SessionMeta::new(5).two_factor_enabled);
    }

    #[test]
    fn only_the_authenticated_state_exposes_metadata() {
        let meta = SessionMeta::new(7);
        assert!(SessionState::Authenticated(meta).is_authenticated());
        assert_eq!(SessionState::Authenticated(meta).meta(), Some(&meta));
        assert!(!SessionState::Anonymous.is_authenticated());
        assert_eq!(SessionState::Anonymous.meta(), None);
        assert_eq!(
            SessionState::TwoFactorPending { error: None }.meta(),
            None,
            "a pending challenge is not a session"
        );
    }
}
