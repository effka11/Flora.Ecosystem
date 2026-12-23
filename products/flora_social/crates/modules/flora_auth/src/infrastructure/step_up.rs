//! Opaque `stepUpToken` (D29): Auth выпускает и проверяет, Messaging потребляет
//! результат через `flora_auth_contracts::StepUpTokenVerifier`.
//!
//! Токен — не JWT: Auth владеет секретом (`Auth:StepUpTokenSecret`, fallback
//! `Jwt:Secret`), формат закрыт этим модулем. `stepUpToken` подтверждает только
//! «пользователь прошёл fresh re-auth»; право на операцию решает вызывающий слой.
//!
//! Формат: `fs2s1.<base64url(payload)>.<base64url(HMAC-SHA256)>`,
//! payload — `v1|{userUuid}|{issuedAtUnix}|{nonceHex}`, MAC-вход —
//! `flora.auth.step-up.v1 | {payload}`. Пользователь привязан к токену и к MAC,
//! поэтому токен нельзя переложить на другого пользователя.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flora_auth_contracts::{BoxFuture, StepUpTokenError, StepUpTokenVerifier, VerifiedStepUpToken};
use flora_shared::config::FloraConfig;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const TOKEN_PREFIX: &str = "fs2s1.";
const TOKEN_DOMAIN: &str = "flora.auth.step-up.v1 | ";
const PAYLOAD_VERSION: &str = "v1";
const MAX_TOKEN_BYTES: usize = 512;
/// Свежесть step-up: 5 минут — «только что повторно вошёл», не «валидная сессия».
pub const STEP_UP_TOKEN_TTL_SECONDS: i64 = 300;
/// Допустимое опережение часов на минцифрах; больше — подозрение на подделку.
const MAX_CLOCK_SKEW_SECONDS: i64 = 60;
const NONCE_BYTES: usize = 16;

type HmacSha256 = Hmac<Sha256>;

/// HMAC-реализация порта; секрет никогда не покидает Auth.
pub struct HmacStepUpTokenVerifier {
    secret: Vec<u8>,
    ttl: Duration,
}

impl std::fmt::Debug for HmacStepUpTokenVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HmacStepUpTokenVerifier")
            .field("secret", &format_args!("<{} redacted>", self.secret.len()))
            .field("ttl_seconds", &self.ttl.whole_seconds())
            .finish()
    }
}

impl HmacStepUpTokenVerifier {
    /// `None` — секрет пуст (fail-closed: любой токен получит `Unavailable`).
    #[must_use]
    pub fn new(secret: impl Into<Vec<u8>>) -> Option<Self> {
        let secret = secret.into();
        if secret.is_empty() {
            return None;
        }
        Some(Self {
            secret,
            ttl: Duration::seconds(STEP_UP_TOKEN_TTL_SECONDS),
        })
    }

    /// Секрет из конфигурации: выделенный `Auth:StepUpTokenSecret`, иначе
    /// `Jwt:Secret` (как у E2E proof-токенов — источник один, кольца разные).
    #[must_use]
    pub fn from_config(cfg: &FloraConfig) -> Option<Self> {
        let secret = cfg
            .get_non_empty("Auth:StepUpTokenSecret")
            .or_else(|| cfg.get_non_empty("Jwt:Secret"))?;
        Self::new(secret)
    }

    #[cfg(test)]
    fn with_ttl(secret: impl Into<Vec<u8>>, ttl: Duration) -> Self {
        Self {
            secret: secret.into(),
            ttl,
        }
    }

    /// Выпуск токена. Используется Auth-эндпоинтом повторной аутентификации;
    /// закрытый формат — свойство Auth, не контракт Messaging.
    pub fn issue(&self, user_uuid: Uuid, now: OffsetDateTime) -> Result<String, StepUpTokenError> {
        let mut nonce = [0_u8; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(|_| StepUpTokenError::Unavailable)?;
        let payload = payload(
            user_uuid,
            now.unix_timestamp(),
            &URL_SAFE_NO_PAD.encode(nonce),
        );
        let mac = self.mac(payload.as_bytes())?;
        Ok(format!(
            "{TOKEN_PREFIX}{}.{}",
            URL_SAFE_NO_PAD.encode(payload.as_bytes()),
            URL_SAFE_NO_PAD.encode(mac)
        ))
    }

    fn mac(&self, payload: &[u8]) -> Result<[u8; 32], StepUpTokenError> {
        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| StepUpTokenError::Unavailable)?;
        mac.update(TOKEN_DOMAIN.as_bytes());
        mac.update(payload);
        Ok(mac.finalize().into_bytes().into())
    }

    fn check(
        &self,
        user_uuid: Uuid,
        token: &str,
        now: OffsetDateTime,
    ) -> Result<(), StepUpTokenError> {
        if token.is_empty() {
            return Err(StepUpTokenError::Missing);
        }
        if token.len() > MAX_TOKEN_BYTES {
            return Err(StepUpTokenError::Malformed);
        }
        let rest = token
            .strip_prefix(TOKEN_PREFIX)
            .ok_or(StepUpTokenError::Malformed)?;
        let (payload_b64, mac_b64) = rest.split_once('.').ok_or(StepUpTokenError::Malformed)?;
        if mac_b64.contains('.') {
            return Err(StepUpTokenError::Malformed);
        }
        let payload = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| StepUpTokenError::Malformed)?;
        let mac = URL_SAFE_NO_PAD
            .decode(mac_b64)
            .map_err(|_| StepUpTokenError::Malformed)?;
        let expected = self.mac(&payload)?;
        if expected.ct_eq(mac.as_slice()).unwrap_u8() != 1 {
            return Err(StepUpTokenError::Malformed);
        }
        let payload = std::str::from_utf8(&payload).map_err(|_| StepUpTokenError::Malformed)?;
        let (token_user, issued_at) = parse_payload(payload)?;
        if token_user != user_uuid {
            return Err(StepUpTokenError::UserMismatch);
        }
        let now_unix = now.unix_timestamp();
        if issued_at > now_unix.saturating_add(MAX_CLOCK_SKEW_SECONDS) {
            return Err(StepUpTokenError::Malformed);
        }
        if now_unix.saturating_sub(issued_at) > self.ttl.whole_seconds() {
            return Err(StepUpTokenError::Expired);
        }
        Ok(())
    }
}

impl StepUpTokenVerifier for HmacStepUpTokenVerifier {
    fn verify_step_up_token<'a>(
        &'a self,
        user_uuid: Uuid,
        token: &'a str,
    ) -> BoxFuture<'a, Result<VerifiedStepUpToken, StepUpTokenError>> {
        Box::pin(async move {
            self.check(user_uuid, token, OffsetDateTime::now_utc())?;
            Ok(VerifiedStepUpToken { user_uuid })
        })
    }
}

fn payload(user_uuid: Uuid, issued_at_unix: i64, nonce_base64_url: &str) -> String {
    format!("{PAYLOAD_VERSION}|{user_uuid}|{issued_at_unix}|{nonce_base64_url}")
}

fn parse_payload(payload: &str) -> Result<(Uuid, i64), StepUpTokenError> {
    let mut parts = payload.split('|');
    let (Some(version), Some(user), Some(issued_at), Some(nonce), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return Err(StepUpTokenError::Malformed);
    };
    if version != PAYLOAD_VERSION {
        return Err(StepUpTokenError::Malformed);
    }
    let user_uuid = Uuid::parse_str(user).map_err(|_| StepUpTokenError::Malformed)?;
    if user_uuid.to_string() != user {
        return Err(StepUpTokenError::Malformed);
    }
    let issued_at: i64 = issued_at.parse().map_err(|_| StepUpTokenError::Malformed)?;
    if nonce.is_empty()
        || !nonce
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(StepUpTokenError::Malformed);
    }
    Ok((user_uuid, issued_at))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "step-up-test-secret";

    fn user() -> Uuid {
        Uuid::from_u128(0x1111)
    }

    fn verifier() -> HmacStepUpTokenVerifier {
        HmacStepUpTokenVerifier::new(SECRET).expect("secret")
    }

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + seconds).expect("timestamp")
    }

    #[test]
    fn issued_token_verifies_for_the_same_user_within_ttl() {
        let verifier = verifier();
        let token = verifier.issue(user(), at(0)).expect("issue");
        assert!(token.starts_with(TOKEN_PREFIX));
        assert!(verifier.check(user(), &token, at(0)).is_ok());
        assert!(
            verifier
                .check(user(), &token, at(STEP_UP_TOKEN_TTL_SECONDS))
                .is_ok()
        );
    }

    #[test]
    fn token_for_another_user_is_rejected() {
        let verifier = verifier();
        let token = verifier.issue(user(), at(0)).expect("issue");
        assert_eq!(
            verifier.check(Uuid::from_u128(0x2222), &token, at(0)),
            Err(StepUpTokenError::UserMismatch)
        );
    }

    #[test]
    fn tampered_payload_or_mac_is_rejected() {
        let verifier = verifier();
        let token = verifier.issue(user(), at(0)).expect("issue");
        let rest = token.strip_prefix(TOKEN_PREFIX).expect("prefix");
        let (payload_b64, mac_b64) = rest.split_once('.').expect("parts");
        let mut payload = URL_SAFE_NO_PAD.decode(payload_b64).expect("payload");
        payload.push(b'x');
        let tampered_payload = format!(
            "{TOKEN_PREFIX}{}.{mac_b64}",
            URL_SAFE_NO_PAD.encode(&payload)
        );
        assert_eq!(
            verifier.check(user(), &tampered_payload, at(0)),
            Err(StepUpTokenError::Malformed)
        );
        let tampered_mac = format!("{TOKEN_PREFIX}{payload_b64}.AAAA");
        assert_eq!(
            verifier.check(user(), &tampered_mac, at(0)),
            Err(StepUpTokenError::Malformed)
        );
    }

    #[test]
    fn expired_and_future_tokens_are_rejected() {
        let verifier = verifier();
        let token = verifier.issue(user(), at(0)).expect("issue");
        assert_eq!(
            verifier.check(user(), &token, at(STEP_UP_TOKEN_TTL_SECONDS + 1)),
            Err(StepUpTokenError::Expired)
        );
        assert_eq!(
            verifier.check(user(), &token, at(-(MAX_CLOCK_SKEW_SECONDS + 1))),
            Err(StepUpTokenError::Malformed)
        );
    }

    #[test]
    fn missing_malformed_and_wrong_secret_tokens_are_rejected() {
        let verifier = verifier();
        assert_eq!(
            verifier.check(user(), "", at(0)),
            Err(StepUpTokenError::Missing)
        );
        assert_eq!(
            verifier.check(user(), "not-a-token", at(0)),
            Err(StepUpTokenError::Malformed)
        );
        let other = HmacStepUpTokenVerifier::new("other-secret").expect("secret");
        let token = other.issue(user(), at(0)).expect("issue");
        assert_eq!(
            verifier.check(user(), &token, at(0)),
            Err(StepUpTokenError::Malformed)
        );
    }

    #[test]
    fn empty_secret_fails_closed() {
        assert!(HmacStepUpTokenVerifier::new("").is_none());
        assert!(HmacStepUpTokenVerifier::new(Vec::new()).is_none());
    }

    #[test]
    fn config_prefers_the_dedicated_secret_and_falls_back_to_jwt() {
        let cfg = FloraConfig::from_layers(
            "Production",
            &[serde_json::json!({ "Jwt": { "Secret": "jwt-secret" } })],
            &[],
        );
        let verifier = HmacStepUpTokenVerifier::from_config(&cfg).expect("fallback");
        let token = verifier.issue(user(), at(0)).expect("issue");
        assert!(verifier.check(user(), &token, at(0)).is_ok());

        let cfg = FloraConfig::from_layers(
            "Production",
            &[serde_json::json!({
                "Jwt": { "Secret": "jwt-secret" },
                "Auth": { "StepUpTokenSecret": "dedicated-secret" }
            })],
            &[],
        );
        let verifier = HmacStepUpTokenVerifier::from_config(&cfg).expect("dedicated");
        let jwt_only = HmacStepUpTokenVerifier::new("jwt-secret").expect("jwt");
        let token = jwt_only.issue(user(), at(0)).expect("issue");
        assert_eq!(
            verifier.check(user(), &token, at(0)),
            Err(StepUpTokenError::Malformed),
            "dedicated secret не должен принимать токен, подписанный Jwt:Secret"
        );
    }

    #[test]
    fn ttl_is_configurable_for_auth_tests() {
        let verifier = HmacStepUpTokenVerifier::with_ttl(SECRET, Duration::seconds(30));
        let token = verifier.issue(user(), at(0)).expect("issue");
        assert!(verifier.check(user(), &token, at(30)).is_ok());
        assert_eq!(
            verifier.check(user(), &token, at(31)),
            Err(StepUpTokenError::Expired)
        );
    }

    #[test]
    fn debug_redacts_the_secret() {
        let rendered = format!("{:?}", verifier());
        assert!(!rendered.contains(SECRET), "{rendered}");
        assert!(rendered.contains("redacted"), "{rendered}");
    }
}
