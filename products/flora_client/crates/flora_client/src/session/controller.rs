//! Session state machine: login, two-factor challenge, refresh single-flight, sign-out.
//!
//! The controller owns no credentials and performs no I/O. The platform adapter runs the requests
//! and reports their outcome:
//!
//! - login: [`SessionController::on_login_authenticated`],
//!   [`SessionController::on_two_factor_required`] or [`SessionController::on_login_rejected`];
//! - the TOTP retry: [`SessionController::complete_two_factor`];
//! - refresh: [`SessionController::begin_refresh`] before the call, then
//!   [`SessionController::complete_refresh`] — or [`SessionController::abandon_refresh`] if the
//!   host deadline fires first;
//! - sign-out: [`SessionController::sign_out`].
//!
//! [`SessionController::begin_refresh`] is the "one refresh owner per platform" gate
//! (`token_lifecycle.md` §1): while a refresh is in flight every further attempt is refused with
//! [`RefreshRefusal::AlreadyInFlight`], so two tabs or two callers cannot rotate the family twice.

use crate::port::Clock;
use crate::session::state::{RefreshResult, SessionMeta, SessionState};

/// Why a refresh may not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshRefusal {
    /// There is no authenticated session to refresh.
    NotAuthenticated,
    /// A refresh is already in flight; the caller must not start a second one.
    AlreadyInFlight,
}

/// Session state machine driven by the platform adapter.
///
/// Time comes from the injected [`Clock`]; the controller reads it only for
/// [`Self::needs_refresh`], so a caller can evaluate the skew without a timer of its own.
pub struct SessionController<C: Clock> {
    clock: C,
    state: SessionState,
    refreshing: bool,
}

impl<C: Clock> SessionController<C> {
    /// A controller with no session.
    #[must_use]
    pub const fn new(clock: C) -> Self {
        Self {
            clock,
            state: SessionState::Anonymous,
            refreshing: false,
        }
    }

    /// The current state.
    #[must_use]
    pub const fn state(&self) -> &SessionState {
        &self.state
    }

    /// Metadata of the authenticated session, if any.
    #[must_use]
    pub const fn meta(&self) -> Option<&SessionMeta> {
        self.state.meta()
    }

    /// Whether a session is established.
    #[must_use]
    pub const fn is_authenticated(&self) -> bool {
        self.state.is_authenticated()
    }

    /// Whether a refresh is in flight.
    #[must_use]
    pub const fn is_refreshing(&self) -> bool {
        self.refreshing
    }

    /// Whether the access token is inside `skew_ms` of its expiry.
    ///
    /// The shell refreshes proactively before a request with this predicate
    /// (`token_lifecycle.md` §2), so the check must be cheap and side-effect free.
    #[must_use]
    pub fn needs_refresh(&self, skew_ms: u64) -> bool {
        let Some(meta) = self.meta() else {
            return false;
        };
        self.clock.now_ms().saturating_add(skew_ms) >= meta.expires_at_ms
    }

    /// Claim the refresh slot before the adapter performs the call.
    ///
    /// # Errors
    ///
    /// [`RefreshRefusal::NotAuthenticated`] without a session, [`RefreshRefusal::AlreadyInFlight`]
    /// when another refresh owns the slot.
    pub fn begin_refresh(&mut self) -> Result<(), RefreshRefusal> {
        if !self.state.is_authenticated() {
            return Err(RefreshRefusal::NotAuthenticated);
        }
        if self.refreshing {
            return Err(RefreshRefusal::AlreadyInFlight);
        }
        self.refreshing = true;
        Ok(())
    }

    /// Apply the outcome of the refresh started by [`Self::begin_refresh`].
    ///
    /// `Transient` keeps the session: a network blip or a 5xx must not sign the user out.
    /// A result that arrives when no refresh is in flight (the host abandoned it, or
    /// [`Self::sign_out`] cleared the slot while the request was in flight) is a stale
    /// completion and is ignored, so it cannot resurrect or drop the current session.
    pub fn complete_refresh(&mut self, result: RefreshResult) {
        if !self.refreshing {
            return;
        }
        self.refreshing = false;
        match result {
            RefreshResult::Refreshed(meta) => self.state = SessionState::Authenticated(meta),
            RefreshResult::Unauthorized => self.state = SessionState::Anonymous,
            RefreshResult::Transient => {}
        }
    }

    /// Release the refresh slot without an outcome (host deadline or cancellation).
    pub fn abandon_refresh(&mut self) {
        self.refreshing = false;
    }

    /// Login succeeded without a second factor.
    pub fn on_login_authenticated(&mut self, meta: SessionMeta) {
        self.state = SessionState::Authenticated(meta);
        self.refreshing = false;
    }

    /// Login needs a TOTP code; `error` carries the rejected-code message when present.
    pub fn on_two_factor_required(&mut self, error: Option<String>) {
        self.state = SessionState::TwoFactorPending { error };
        self.refreshing = false;
    }

    /// Login was rejected (bad password, unknown account, rate limit surfaced as rejection).
    pub fn on_login_rejected(&mut self) {
        self.state = SessionState::Anonymous;
        self.refreshing = false;
    }

    /// The TOTP retry succeeded. Ignored unless a two-factor challenge is pending, so a late
    /// completion after [`Self::on_login_rejected`] or [`Self::sign_out`] cannot open a session.
    pub fn complete_two_factor(&mut self, meta: SessionMeta) {
        if !matches!(self.state, SessionState::TwoFactorPending { .. }) {
            return;
        }
        self.state = SessionState::Authenticated(meta);
        self.refreshing = false;
    }

    /// Apply `/api/auth/me`'s two-factor flag to an authenticated session.
    pub fn set_two_factor_enabled(&mut self, enabled: bool) {
        if let SessionState::Authenticated(meta) = &mut self.state {
            meta.two_factor_enabled = enabled;
        }
    }

    /// Sign out: no session, no in-flight refresh.
    pub fn sign_out(&mut self) {
        self.state = SessionState::Anonymous;
        self.refreshing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Clock that always reports the value it was created with.
    struct FixedClock(Cell<u64>);

    impl FixedClock {
        fn new(now_ms: u64) -> Self {
            Self(Cell::new(now_ms))
        }

        fn set(&self, now_ms: u64) {
            self.0.set(now_ms);
        }
    }

    impl Clock for FixedClock {
        fn now_ms(&self) -> u64 {
            self.0.get()
        }
    }

    fn controller(now_ms: u64) -> SessionController<FixedClock> {
        SessionController::new(FixedClock::new(now_ms))
    }

    #[test]
    fn a_new_controller_is_anonymous() {
        let mut controller = controller(0);
        assert_eq!(controller.state(), &SessionState::Anonymous);
        assert!(!controller.is_authenticated());
        assert!(
            !controller.needs_refresh(0),
            "nothing to refresh without a session"
        );
        assert_eq!(
            controller.begin_refresh(),
            Err(RefreshRefusal::NotAuthenticated)
        );
    }

    #[test]
    fn login_without_two_factor_authenticates() {
        let mut controller = controller(1_000);
        controller.on_login_authenticated(SessionMeta::new(10_000).with_profile_completion(true));
        assert_eq!(
            controller.state(),
            &SessionState::Authenticated(SessionMeta::new(10_000).with_profile_completion(true))
        );
        assert!(!controller.is_refreshing());
    }

    #[test]
    fn the_two_factor_challenge_keeps_the_rejection_message() {
        let mut controller = controller(0);
        controller.on_two_factor_required(Some("Неверный код".to_owned()));
        assert_eq!(
            controller.state(),
            &SessionState::TwoFactorPending {
                error: Some("Неверный код".to_owned())
            }
        );
        assert!(!controller.is_authenticated());

        controller.complete_two_factor(SessionMeta::new(5_000));
        assert!(controller.is_authenticated());
        assert_eq!(
            controller.state(),
            &SessionState::Authenticated(SessionMeta::new(5_000))
        );
    }

    #[test]
    fn a_clean_challenge_has_no_error() {
        let mut controller = controller(0);
        controller.on_two_factor_required(None);
        assert_eq!(
            controller.state(),
            &SessionState::TwoFactorPending { error: None }
        );
    }

    #[test]
    fn a_rejected_login_returns_to_anonymous_and_drops_the_challenge() {
        let mut controller = controller(0);
        controller.on_two_factor_required(None);
        controller.on_login_rejected();
        assert_eq!(controller.state(), &SessionState::Anonymous);
    }

    #[test]
    fn needs_refresh_covers_the_skew_window() {
        let mut controller = controller(9_000);
        controller.on_login_authenticated(SessionMeta::new(10_000));

        assert!(
            !controller.needs_refresh(999),
            "999 ms before the expiry is outside a 999 ms skew"
        );
        assert!(
            controller.needs_refresh(1_000),
            "the skew reaches the expiry"
        );
        assert!(controller.needs_refresh(5_000), "inside the skew window");

        controller.clock.set(10_000);
        assert!(
            controller.needs_refresh(0),
            "at the expiry the token must be refreshed"
        );
    }

    #[test]
    fn a_refresh_is_single_flight() {
        let mut controller = controller(0);
        controller.on_login_authenticated(SessionMeta::new(10_000));

        assert_eq!(controller.begin_refresh(), Ok(()));
        assert!(controller.is_refreshing());
        assert_eq!(
            controller.begin_refresh(),
            Err(RefreshRefusal::AlreadyInFlight),
            "a second caller must not start another refresh"
        );

        controller.complete_refresh(RefreshResult::Refreshed(SessionMeta::new(20_000)));
        assert!(!controller.is_refreshing());
        assert_eq!(
            controller.begin_refresh(),
            Ok(()),
            "the slot is free once the outcome is applied"
        );
    }

    #[test]
    fn a_transient_refresh_failure_keeps_the_session() {
        let mut controller = controller(0);
        controller.on_login_authenticated(SessionMeta::new(10_000));
        assert_eq!(controller.begin_refresh(), Ok(()));

        controller.complete_refresh(RefreshResult::Transient);
        assert!(
            controller.is_authenticated(),
            "a network blip must not sign the user out"
        );
        assert_eq!(
            controller.meta(),
            Some(&SessionMeta::new(10_000)),
            "the old expiry survives until a successful rotation"
        );
        assert!(!controller.is_refreshing());
    }

    #[test]
    fn an_unauthorized_refresh_drops_the_session() {
        let mut controller = controller(0);
        controller.on_login_authenticated(SessionMeta::new(10_000));
        assert_eq!(controller.begin_refresh(), Ok(()));

        controller.complete_refresh(RefreshResult::Unauthorized);
        assert_eq!(controller.state(), &SessionState::Anonymous);
        assert!(!controller.is_refreshing());
    }

    #[test]
    fn an_abandoned_refresh_frees_the_slot() {
        let mut controller = controller(0);
        controller.on_login_authenticated(SessionMeta::new(10_000));
        assert_eq!(controller.begin_refresh(), Ok(()));

        controller.abandon_refresh();
        assert!(!controller.is_refreshing());
        assert_eq!(controller.begin_refresh(), Ok(()));
        assert!(
            controller.is_authenticated(),
            "abandoning does not touch the session"
        );
    }

    #[test]
    fn sign_out_clears_the_session_and_any_in_flight_refresh() {
        let mut controller = controller(0);
        controller.on_login_authenticated(SessionMeta::new(10_000));
        assert_eq!(controller.begin_refresh(), Ok(()));

        controller.sign_out();
        assert_eq!(controller.state(), &SessionState::Anonymous);
        assert!(!controller.is_refreshing());
        assert_eq!(
            controller.begin_refresh(),
            Err(RefreshRefusal::NotAuthenticated)
        );
    }

    #[test]
    fn the_two_factor_flag_only_changes_an_authenticated_session() {
        let mut controller = controller(0);
        controller.set_two_factor_enabled(true);
        assert_eq!(
            controller.state(),
            &SessionState::Anonymous,
            "the flag cannot invent a session"
        );

        controller.on_login_authenticated(SessionMeta::new(10_000));
        controller.set_two_factor_enabled(true);
        assert_eq!(
            controller.meta(),
            Some(&SessionMeta::new(10_000).with_two_factor(true))
        );
        controller.set_two_factor_enabled(false);
        assert_eq!(controller.meta(), Some(&SessionMeta::new(10_000)));
    }

    #[test]
    fn a_late_refresh_result_after_sign_out_does_not_resurrect_the_session() {
        let mut controller = controller(0);
        controller.on_login_authenticated(SessionMeta::new(10_000));
        assert_eq!(controller.begin_refresh(), Ok(()));

        controller.sign_out();
        controller.complete_refresh(RefreshResult::Refreshed(SessionMeta::new(20_000)));

        assert_eq!(
            controller.state(),
            &SessionState::Anonymous,
            "a refresh that finishes after sign-out must not authenticate"
        );
        assert!(!controller.is_refreshing());
    }

    #[test]
    fn a_stale_refresh_result_after_abandon_is_ignored() {
        let mut controller = controller(0);
        controller.on_login_authenticated(SessionMeta::new(10_000));
        assert_eq!(controller.begin_refresh(), Ok(()));
        controller.abandon_refresh();

        controller.complete_refresh(RefreshResult::Refreshed(SessionMeta::new(20_000)));
        assert_eq!(
            controller.meta(),
            Some(&SessionMeta::new(10_000)),
            "an abandoned refresh cannot replace the session metadata"
        );

        controller.begin_refresh().expect("slot is free again");
        controller.abandon_refresh();
        controller.complete_refresh(RefreshResult::Unauthorized);
        assert!(
            controller.is_authenticated(),
            "a stale 401 from an abandoned refresh cannot sign the user out"
        );
    }

    #[test]
    fn a_late_two_factor_completion_without_a_challenge_is_ignored() {
        let mut controller = controller(0);
        controller.on_two_factor_required(None);
        controller.on_login_rejected();

        controller.complete_two_factor(SessionMeta::new(5_000));
        assert_eq!(controller.state(), &SessionState::Anonymous);

        controller.on_login_authenticated(SessionMeta::new(10_000));
        controller.complete_two_factor(SessionMeta::new(5_000));
        assert_eq!(
            controller.meta(),
            Some(&SessionMeta::new(10_000)),
            "a late TOTP completion cannot replace an established session"
        );
    }
}
