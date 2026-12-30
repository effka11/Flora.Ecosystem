//! Login handoff — the I/O-free half of `products/fscp/ts/src/login_handoff.ts`.
//!
//! ЗАЧЕМ. Пароль доступен клиенту только в момент логина. Дашборд резолвит FSCP-материал
//! беспарольно, поэтому если логин-синк не успел восстановить ключи из-за транзиентного
//! сбоя, пользователю пришлось бы вручную ввести тот же самый пароль секунду после входа.
//! Handoff доигрывает restore молча, один раз, тем же паролем.
//!
//! МОДЕЛЬ УГРОЗ (перенесена из TS):
//!
//! - хранится пароль аккаунта в plaintext, привязанный к одному нормализованному
//!   владельцу, плюс момент истечения;
//! - живёт не дольше `ttl` и не более одного `take` — что наступит раньше; никакой
//!   персистентности, никакого глобального состояния;
//! - окно экспозиции минимально: значение кладётся только после успешного логина и только
//!   когда restore действительно был нужен и упал именно транзиентно.
//!
//! Что отличается от TS, и почему:
//!
//! - В TS запись живёт в module-scope синглтоне с best-effort `setTimeout`-очисткой.
//!   Здесь это [`LoginHandoff`] — обычный экземпляр, а время приходит параметром
//!   `now_ms`: ambient clock и таймеры ядру `fscp-client` запрещены
//!   (`tools/check_fscp_purity.mjs`, ADR-16 `FscpInput { now, rng }`). Авторитетной проверкой
//!   срока в TS тоже был wall-clock, а не таймер (в фоновой вкладке таймеры троттлятся),
//!   так что поведение, наблюдаемое вызывающим, совпадает.
//! - Пароль лежит в [`Zeroizing`] и вычищается при замене, `take` и `clear`; `Debug`
//!   редактирует значение.

use std::fmt;

use zeroize::Zeroizing;

/// Default lifetime of a stashed password: 90 s (`DEFAULT_TTL_MS` in the TS SoT).
///
/// Re-exported from the crate root as
/// [`LOGIN_HANDOFF_DEFAULT_TTL_MS`](crate::LOGIN_HANDOFF_DEFAULT_TTL_MS).
pub const DEFAULT_TTL_MS: i64 = 90_000;

/// One stashed password, until `take` or replacement.
struct StashedEntry {
    owner_norm: String,
    password: Zeroizing<String>,
    expires_at_ms: i64,
}

/// Single-use, in-memory transfer of an already-proven account password.
///
/// At most one entry exists per instance, and an instance holds no globals: two of them are
/// fully independent, which is what a host test can rely on in place of the TS module-scope
/// singleton. Callers pass the wall clock in — the struct never reads it.
#[derive(Default)]
pub struct LoginHandoff {
    entry: Option<StashedEntry>,
}

impl LoginHandoff {
    /// An empty handoff.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `stashProvenAccountPassword`: record a just-proven password for one silent restore.
    ///
    /// Call this ONLY when a restore was actually attempted and failed transiently — never on
    /// success (nothing to hand off) and never on `wrong_password` / `backup_not_found`
    /// (retrying the same password silently cannot help and only widens the exposure window).
    ///
    /// No-op for a blank owner or a whitespace-only password: there is nothing useful to
    /// stash, and a rejected call must not clobber a previously stashed value.
    ///
    /// A later call replaces the earlier entry instead of stacking. A negative `ttl_ms` is
    /// clamped to zero, which makes the entry expire immediately at `now_ms`.
    pub fn stash(&mut self, owner: &str, password: &str, ttl_ms: Option<i64>, now_ms: i64) {
        let owner = normalize_owner(owner);
        if owner.is_empty() || password.trim().is_empty() {
            return;
        }

        let ttl_ms = ttl_ms.unwrap_or(DEFAULT_TTL_MS).max(0);
        self.entry = Some(StashedEntry {
            owner_norm: owner,
            password: Zeroizing::new(password.to_owned()),
            expires_at_ms: now_ms.saturating_add(ttl_ms),
        });
    }

    /// `takeProvenAccountPassword`: the stashed password for `owner`, or `None`.
    ///
    /// Single-use: whatever is stashed is consumed regardless of outcome. A foreign entry is
    /// dropped too rather than left for a later `take` to stumble into — two logins racing in
    /// one host must not hand account A's password to the caller resolving account B, so
    /// "wrong owner" and "found nothing" are observably the same.
    ///
    /// Expiry is checked against `now_ms` here, not at stash time: the caller's clock is the
    /// only authority.
    pub fn take(&mut self, owner: &str, now_ms: i64) -> Option<String> {
        let entry = self.entry.take()?;

        if entry.owner_norm != normalize_owner(owner) {
            return None;
        }
        if now_ms >= entry.expires_at_ms {
            return None;
        }

        Some(entry.password.as_str().to_owned())
    }

    /// `clearProvenAccountPassword`: drops any stashed password unconditionally.
    ///
    /// Intended for session-cleared / logout hooks; a no-op when nothing is stashed.
    pub fn clear(&mut self) {
        self.entry = None;
    }
}

/// `normalizeOwner`: trim and lowercase, so `"  ABC "` and `"abc"` name one account.
fn normalize_owner(owner: &str) -> String {
    owner.trim().to_lowercase()
}

impl fmt::Debug for LoginHandoff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("LoginHandoff");
        match &self.entry {
            Some(entry) => debug
                .field("owner_norm", &entry.owner_norm)
                .field("password", &"<redacted>")
                .field("expires_at_ms", &entry.expires_at_ms),
            None => debug.field("entry", &"<none>"),
        }
        .finish()
    }
}
