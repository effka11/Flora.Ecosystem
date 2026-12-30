//! DPoP proof verification (RFC 9449, ES256) и per-instance replay-cache.
//!
//! Гейт P7-1 (W9a): native public edge переходит с plain Bearer на sender-constrained
//! токены. Проверка полностью локальна — ни БД, ни Redis на hot path
//! (`token_lifecycle.md` §3, choice 40).
//!
//! # Replay-cache: ёмкость, потеря и failover
//!
//! Кэш `jti` — **per-instance in-memory** и ключуется парой `(jkt, jti)`. Из этого
//! следует записанное принятое поведение:
//!
//! - рестарт процесса, переезд запроса на другой инстанс и вытеснение записи
//!   означают, что proof, уже принятый этим инстансом, может быть принят повторно
//!   в пределах своего окна: `iat` ± [`DPOP_PROOF_WINDOW_SECONDS`], то есть
//!   ≤ 2 × 60 = 120 с;
//! - replay-защита усиливается ingress-маршрутизацией sticky-by-`jkt` при >1
//!   инстансе (owner infrastructure, `token_lifecycle.md` §3); второго хранилища
//!   (Redis) на native hot path не вводится;
//! - **ёмкость ограничена дважды:** на `jkt` ([`DPOP_REPLAY_PER_JKT_CAPACITY`]), чтобы
//!   один ключ не вытеснил весь кэш, и глобально ([`DPOP_REPLAY_CACHE_CAPACITY`]);
//! - при переполнении сначала удаляются истёкшие записи, затем вытесняется живая
//!   запись с самым ранним `expires_at` (в подмножестве `jkt` — для per-key cap).
//!   Принятое следствие то же, что и при рестарте: вытесненный `jti` может быть
//!   принят повторно один раз внутри своего TTL. Отказ клиенту вместо вытеснения
//!   сделал бы флуд одного клиента отказом для всех; хост остаётся доступным.
//! - `CacheUnavailable` (→ HTTP 503) остаётся только для непригодного кэша:
//!   отравленный mutex или нулевая ёмкость.
//!
//! # Часы
//!
//! TTL и окно считаются по unix-секундам, переданным вызывающей стороной
//! ([`unix_now_seconds`] в продакшене). Перевод системных часов назад может
//! продлить жизнь записи, вперёд — сократить; proof при этом всё равно ограничен
//! окном `iat`.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::Uri;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flora_auth_contracts::{
    DpopProofRequest, DpopProofVerifier, DpopVerificationError, DpopVerifiedProof,
};
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Окно приёма proof: `iat` принимается ровно в `[now − 60, now + 60]`
/// (`token_lifecycle.md` §3: «`iat` ±60 s»).
pub const DPOP_PROOF_WINDOW_SECONDS: i64 = 60;

/// TTL записи replay-cache: не меньше двух окон, чтобы proof не мог пережить запись.
pub const DPOP_REPLAY_TTL_SECONDS: i64 = 2 * DPOP_PROOF_WINDOW_SECONDS;

/// Ёмкость replay-cache на инстанс: ~8k живых `(jkt, jti)`.
pub const DPOP_REPLAY_CACHE_CAPACITY: usize = 8_192;

/// Предел живых записей на один `jkt`: один ключ (или один клиент) не может занять
/// весь кэш и сделать native edge недоступным для остальных.
pub const DPOP_REPLAY_PER_JKT_CAPACITY: usize = 32;

/// Предел длины `jti` — граница памяти кэша на недоверенный ввод.
pub const DPOP_MAX_JTI_LEN: usize = 256;

/// Предел длины proof: ES256-профиль с EC-ключом укладывается в ~1 KB; больше —
/// не наш формат, и разбирать его незачем.
pub const DPOP_MAX_PROOF_LEN: usize = 4_096;

/// `typ` заголовка DPoP proof (RFC 9449 §4.2).
pub const DPOP_PROOF_TYP: &str = "dpop+jwt";

/// Единственный поддерживаемый алгоритм (choice 40: ES256).
pub const DPOP_PROOF_ALG: &str = "ES256";

/// Кривая JWK: P-256.
pub const DPOP_PROOF_CURVE: &str = "P-256";

const COORDINATE_LEN: usize = 32;
const UNCOMPRESSED_POINT_PREFIX: u8 = 0x04;

/// Ключ replay-cache: пара (`jkt`, `jti`).
type ReplayKey = (String, String);
/// Записи replay-cache: ключ → unix-секунды истечения.
type ReplayEntries = HashMap<ReplayKey, i64>;

/// Текущее время в unix-секундах — единственный источник часов для проверки.
#[must_use]
pub fn unix_now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Нормализация `htu` (RFC 9449 §4.3 → RFC 3986 §6.2.2).
///
/// Остаются scheme, host, port и path; query и fragment отбрасываются, scheme и
/// authority приводятся к нижнему регистру, дефолтный порт схемы опускается.
/// `None` — строку нельзя разобрать как абсолютный URI.
#[must_use]
pub fn normalize_htu(raw: &str) -> Option<String> {
    let without_fragment = raw.split('#').next()?.trim();
    if without_fragment.is_empty() {
        return None;
    }
    let uri: Uri = without_fragment.parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    // Native public edge — только HTTP(S): иная схема не может быть `htu` запроса.
    if !matches!(scheme.as_str(), "http" | "https") {
        return None;
    }
    let authority = uri.authority()?;
    if authority.as_str().is_empty() || authority.as_str().contains('@') {
        return None;
    }
    let mut authority_text = authority.as_str().to_ascii_lowercase();
    if let Some(port) = authority.port_u16() {
        let default_port = match scheme.as_str() {
            "http" => Some(80),
            "https" => Some(443),
            _ => None,
        };
        if default_port == Some(port) {
            let suffix = format!(":{port}");
            if let Some(stripped) = authority_text.strip_suffix(&suffix) {
                authority_text = stripped.to_string();
            }
        }
    }
    let path = uri.path();
    let path = if path.is_empty() { "/" } else { path };
    Some(format!("{scheme}://{authority_text}{path}"))
}

/// Проверка DPoP proof + replay-cache. Порт — [`DpopProofVerifier`].
pub struct DpopVerifier {
    replay: DpopReplayCache,
}

impl DpopVerifier {
    #[must_use]
    pub fn new() -> Self {
        Self {
            replay: DpopReplayCache::default(),
        }
    }

    /// Проверяющая копия с явной глобальной ёмкостью кэша (тесты и настройка инстанса).
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            replay: DpopReplayCache::new(capacity, DPOP_REPLAY_TTL_SECONDS),
        }
    }

    /// Проверяющая копия с явными глобальной и per-`jkt` ёмкостями (тесты).
    #[must_use]
    pub fn with_limits(capacity: usize, per_jkt_capacity: usize) -> Self {
        Self {
            replay: DpopReplayCache::with_limits(
                capacity,
                per_jkt_capacity,
                DPOP_REPLAY_TTL_SECONDS,
            ),
        }
    }

    /// Проверка с явным временем — детерминированные тесты окна и TTL.
    pub fn verify_at(
        &self,
        request: &DpopProofRequest,
        now_unix: i64,
    ) -> Result<DpopVerifiedProof, DpopVerificationError> {
        let mut parts = request.proof.split('.');
        let (Some(header_part), Some(payload_part), Some(signature_part), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(DpopVerificationError::Malformed);
        };
        if header_part.is_empty() || payload_part.is_empty() || signature_part.is_empty() {
            return Err(DpopVerificationError::Malformed);
        }
        if request.proof.len() > DPOP_MAX_PROOF_LEN {
            return Err(DpopVerificationError::Malformed);
        }

        let header = decode_json_object(header_part)?;
        match header.get("typ").and_then(Value::as_str) {
            Some(typ) if typ.eq_ignore_ascii_case(DPOP_PROOF_TYP) => {}
            _ => return Err(DpopVerificationError::UnsupportedType),
        }
        match header.get("alg").and_then(Value::as_str) {
            Some(alg) if alg == DPOP_PROOF_ALG => {}
            _ => return Err(DpopVerificationError::UnsupportedAlgorithm),
        }
        let jwk = header
            .get("jwk")
            .and_then(Value::as_object)
            .ok_or(DpopVerificationError::InvalidPublicKey)?;
        let (jkt, verifying_key) = ec_p256_key(jwk)?;

        let signature_bytes = URL_SAFE_NO_PAD
            .decode(signature_part)
            .map_err(|_| DpopVerificationError::Malformed)?;
        let signature = Signature::from_slice(&signature_bytes)
            .map_err(|_| DpopVerificationError::SignatureMismatch)?;
        let signing_input = format!("{header_part}.{payload_part}");
        verifying_key
            .verify(signing_input.as_bytes(), &signature)
            .map_err(|_| DpopVerificationError::SignatureMismatch)?;

        let claims = decode_json_object(payload_part)?;

        match claims.get("htm").and_then(Value::as_str) {
            Some(htm) if htm == request.method => {}
            _ => return Err(DpopVerificationError::MethodMismatch),
        }

        let htu = claims
            .get("htu")
            .and_then(Value::as_str)
            .ok_or(DpopVerificationError::UrlMismatch)?;
        let (Some(presented), Some(expected)) = (normalize_htu(htu), normalize_htu(&request.url))
        else {
            return Err(DpopVerificationError::UrlMismatch);
        };
        if presented != expected {
            return Err(DpopVerificationError::UrlMismatch);
        }

        let issued_at = claims
            .get("iat")
            .and_then(Value::as_i64)
            .ok_or(DpopVerificationError::Malformed)?;
        if issued_at < now_unix.saturating_sub(DPOP_PROOF_WINDOW_SECONDS)
            || issued_at > now_unix.saturating_add(DPOP_PROOF_WINDOW_SECONDS)
        {
            return Err(DpopVerificationError::IssuedAtOutOfWindow);
        }

        let jti = claims.get("jti").and_then(Value::as_str).unwrap_or("");
        if jti.trim().is_empty() {
            return Err(DpopVerificationError::MissingJti);
        }
        if jti.len() > DPOP_MAX_JTI_LEN {
            return Err(DpopVerificationError::JtiTooLong);
        }

        if let Some(access_token) = request.access_token.as_deref() {
            let ath = claims
                .get("ath")
                .and_then(Value::as_str)
                .ok_or(DpopVerificationError::MissingAth)?;
            if ath != access_token_hash(access_token) {
                return Err(DpopVerificationError::AthMismatch);
            }
        }

        if let Some(expected) = request.expected_jkt.as_deref()
            && expected != jkt
        {
            return Err(DpopVerificationError::JktMismatch);
        }

        self.replay.check_and_insert_at(&jkt, jti, now_unix)?;

        Ok(DpopVerifiedProof::new(jkt, jti))
    }
}

impl Default for DpopVerifier {
    fn default() -> Self {
        Self::new()
    }
}

impl DpopProofVerifier for DpopVerifier {
    fn verify_proof(
        &self,
        request: &DpopProofRequest,
    ) -> Result<DpopVerifiedProof, DpopVerificationError> {
        self.verify_at(request, unix_now_seconds())
    }
}

/// In-memory кэш одноразовых `jti` в разрезе `jkt`.
///
/// Вставка атомарна (один mutex на весь кэш): либо запись появляется ровно один
/// раз, либо приходит `Replay`. Живые записи вытесняются только при переполнении
/// (сначала истёкшие, затем самая ранняя по `expires_at`) — см. модульную
/// документацию.
pub struct DpopReplayCache {
    capacity: usize,
    per_jkt_capacity: usize,
    ttl_seconds: i64,
    entries: Mutex<ReplayEntries>,
}

impl DpopReplayCache {
    #[must_use]
    pub fn new(capacity: usize, ttl_seconds: i64) -> Self {
        Self::with_limits(capacity, DPOP_REPLAY_PER_JKT_CAPACITY, ttl_seconds)
    }

    /// Явные лимиты: глобальная ёмкость и предел живых записей на `jkt`.
    #[must_use]
    pub fn with_limits(capacity: usize, per_jkt_capacity: usize, ttl_seconds: i64) -> Self {
        Self {
            capacity,
            per_jkt_capacity,
            ttl_seconds,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Атомарная вставка «ровно один раз».
    ///
    /// `Ok(())` — `(jkt, jti)` встречается впервые и зафиксирован.
    /// `Err(Replay)` — запись жива. `Err(CacheUnavailable)` — кэш непригоден
    /// (отравленный mutex или нулевая ёмкость): fail closed.
    pub fn check_and_insert_at(
        &self,
        jkt: &str,
        jti: &str,
        now_unix: i64,
    ) -> Result<(), DpopVerificationError> {
        if self.capacity == 0 || self.per_jkt_capacity == 0 {
            return Err(DpopVerificationError::CacheUnavailable);
        }
        let key = (jkt.to_string(), jti.to_string());
        let mut entries = self.lock()?;

        match entries.get(&key) {
            Some(&expires_at) if expires_at > now_unix => {
                return Err(DpopVerificationError::Replay);
            }
            Some(_) => {
                entries.remove(&key);
            }
            None => {}
        }

        // Per-`jkt` cap: один ключ не может вытеснить весь кэш.
        let same_key = entries.keys().filter(|(key_jkt, _)| key_jkt == jkt).count();
        if same_key >= self.per_jkt_capacity {
            evict_oldest(&mut entries, |(key_jkt, _)| key_jkt == jkt);
        }

        // Глобальный cap: сначала истёкшие, затем самая ранняя живая запись.
        if entries.len() >= self.capacity {
            entries.retain(|_, expires_at| *expires_at > now_unix);
            if entries.len() >= self.capacity {
                evict_oldest(&mut entries, |_| true);
            }
        }

        entries.insert(key, now_unix.saturating_add(self.ttl_seconds));
        Ok(())
    }

    /// Удалить истёкшие записи; фоновая уборка не обязательна для корректности.
    pub fn prune_expired_at(&self, now_unix: i64) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.retain(|_, expires_at| *expires_at > now_unix);
        }
    }

    /// Число записей (включая истёкшие до уборки).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn lock(&self) -> Result<MutexGuard<'_, ReplayEntries>, DpopVerificationError> {
        // Отравленный mutex означает неизвестное состояние replay-защиты: heal
        // здесь разрешил бы replay, поэтому отказ.
        self.entries
            .lock()
            .map_err(|_| DpopVerificationError::CacheUnavailable)
    }
}

impl Default for DpopReplayCache {
    fn default() -> Self {
        Self::new(DPOP_REPLAY_CACHE_CAPACITY, DPOP_REPLAY_TTL_SECONDS)
    }
}

/// Удалить из `entries` запись с самым ранним `expires_at` среди подмножества.
fn evict_oldest<F>(entries: &mut ReplayEntries, in_subset: F)
where
    F: Fn(&ReplayKey) -> bool,
{
    let oldest = entries
        .iter()
        .filter(|(key, _)| in_subset(key))
        .min_by_key(|(_, expires_at)| **expires_at)
        .map(|(key, _)| key.clone());
    if let Some(key) = oldest {
        entries.remove(&key);
    }
}

fn decode_json_object(part: &str) -> Result<Map<String, Value>, DpopVerificationError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(part)
        .map_err(|_| DpopVerificationError::Malformed)?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| DpopVerificationError::Malformed)?;
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(DpopVerificationError::Malformed),
    }
}

fn ec_p256_key(jwk: &Map<String, Value>) -> Result<(String, VerifyingKey), DpopVerificationError> {
    // Приватный материал в proof не принимается ни при каких условиях.
    if jwk.contains_key("d") {
        return Err(DpopVerificationError::InvalidPublicKey);
    }
    if jwk.get("kty").and_then(Value::as_str) != Some("EC") {
        return Err(DpopVerificationError::UnsupportedCurve);
    }
    if jwk.get("crv").and_then(Value::as_str) != Some(DPOP_PROOF_CURVE) {
        return Err(DpopVerificationError::UnsupportedCurve);
    }
    let x = decode_coordinate(jwk.get("x"))?;
    let y = decode_coordinate(jwk.get("y"))?;

    let mut sec1 = [0_u8; 1 + 2 * COORDINATE_LEN];
    sec1[0] = UNCOMPRESSED_POINT_PREFIX;
    sec1[1..1 + COORDINATE_LEN].copy_from_slice(&x);
    sec1[1 + COORDINATE_LEN..].copy_from_slice(&y);
    let verifying_key = VerifyingKey::from_sec1_bytes(&sec1)
        .map_err(|_| DpopVerificationError::InvalidPublicKey)?;

    Ok((jwk_thumbprint(&x, &y), verifying_key))
}

fn decode_coordinate(value: Option<&Value>) -> Result<[u8; COORDINATE_LEN], DpopVerificationError> {
    let raw = value
        .and_then(Value::as_str)
        .ok_or(DpopVerificationError::InvalidPublicKey)?;
    let decoded = URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| DpopVerificationError::InvalidPublicKey)?;
    <[u8; COORDINATE_LEN]>::try_from(decoded.as_slice())
        .map_err(|_| DpopVerificationError::InvalidPublicKey)
}

/// RFC 7638 thumbprint EC-ключа: SHA-256 над каноническим JSON без пробелов.
fn jwk_thumbprint(x: &[u8; COORDINATE_LEN], y: &[u8; COORDINATE_LEN]) -> String {
    let canonical = format!(
        "{{\"crv\":\"{DPOP_PROOF_CURVE}\",\"kty\":\"EC\",\"x\":\"{}\",\"y\":\"{}\"}}",
        URL_SAFE_NO_PAD.encode(x),
        URL_SAFE_NO_PAD.encode(y),
    );
    URL_SAFE_NO_PAD.encode(Sha256::digest(canonical.as_bytes()))
}

fn access_token_hash(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::Signer as _;
    use serde_json::json;

    use super::*;

    const NOW: i64 = 1_800_000_000;
    const URL: &str = "https://api.flora-s.net/api/feed";
    const METHOD: &str = "GET";

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_slice(&[seed; 32]).expect("скаляр в диапазоне")
    }

    fn jwk(seed: u8) -> Value {
        let point = signing_key(seed).verifying_key().to_encoded_point(false);
        json!({
            "kty": "EC",
            "crv": "P-256",
            "x": URL_SAFE_NO_PAD.encode(point.x().expect("x")),
            "y": URL_SAFE_NO_PAD.encode(point.y().expect("y")),
        })
    }

    fn claims(method: &str, url: &str, iat: i64, jti: &str) -> Value {
        json!({ "htm": method, "htu": url, "iat": iat, "jti": jti })
    }

    fn sign_proof(header: Value, claims: &Value, seed: u8) -> String {
        let header = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).expect("header"));
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("claims"));
        let signing_input = format!("{header}.{payload}");
        let signature: Signature = signing_key(seed).sign(signing_input.as_bytes());
        format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        )
    }

    fn dpop_header(jwk: Value) -> Value {
        json!({ "typ": "dpop+jwt", "alg": "ES256", "jwk": jwk })
    }

    fn valid_proof(seed: u8, jti: &str) -> String {
        sign_proof(dpop_header(jwk(seed)), &claims(METHOD, URL, NOW, jti), seed)
    }

    fn verify(proof: &str) -> Result<DpopVerifiedProof, DpopVerificationError> {
        verify_with(proof, None, None)
    }

    fn verify_with(
        proof: &str,
        access_token: Option<&str>,
        expected_jkt: Option<&str>,
    ) -> Result<DpopVerifiedProof, DpopVerificationError> {
        let request = DpopProofRequest::new(proof, METHOD, URL)
            .with_access_token(access_token)
            .with_expected_jkt(expected_jkt);
        DpopVerifier::new().verify_at(&request, NOW)
    }

    #[test]
    fn valid_proof_is_accepted_and_yields_thumbprint() {
        let verifier = DpopVerifier::new();
        let proof = valid_proof(7, "nonce-1");
        let verified = verifier
            .verify_at(&DpopProofRequest::new(&proof, METHOD, URL), NOW)
            .expect("proof принят");
        assert_eq!(verified.jti, "nonce-1");
        // RFC 7638 thumbprint — 32 байта → 43 символа base64url без padding.
        assert_eq!(verified.jkt.len(), 43);
    }

    #[test]
    fn thumbprint_matches_independent_sha256_of_the_canonical_json() {
        // Известный EC P-256 ключ из JOSE-примеров (RFC 7517 Appendix A): канонический
        // JSON в порядке RFC 7638, ожидаемый digest посчитан независимой реализацией.
        let x = URL_SAFE_NO_PAD
            .decode("NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs")
            .expect("x");
        let y = URL_SAFE_NO_PAD
            .decode("Sa1iS1CMBg9w6u7ZXY0JHrMnaJjCH_bBQq3ZlL8aXaY")
            .expect("y");
        let x = <[u8; COORDINATE_LEN]>::try_from(x.as_slice()).expect("x len");
        let y = <[u8; COORDINATE_LEN]>::try_from(y.as_slice()).expect("y len");
        let canonical = format!(
            "{{\"crv\":\"P-256\",\"kty\":\"EC\",\"x\":\"{}\",\"y\":\"{}\"}}",
            URL_SAFE_NO_PAD.encode(x),
            URL_SAFE_NO_PAD.encode(y),
        );
        assert_eq!(
            canonical,
            r#"{"crv":"P-256","kty":"EC","x":"NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs","y":"Sa1iS1CMBg9w6u7ZXY0JHrMnaJjCH_bBQq3ZlL8aXaY"}"#
        );
        assert_eq!(
            jwk_thumbprint(&x, &y),
            "dibnthRjK92LVF9ALI7pjjahH2Xf-jkQ0SWk-N79vRA"
        );
    }

    #[test]
    fn htm_tamper_is_rejected_after_resigning() {
        let proof = sign_proof(dpop_header(jwk(7)), &claims("POST", URL, NOW, "nonce-1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::MethodMismatch));
    }

    #[test]
    fn htu_tamper_is_rejected_after_resigning() {
        let proof = sign_proof(
            dpop_header(jwk(7)),
            &claims(METHOD, "https://api.flora-s.net/api/admin", NOW, "nonce-1"),
            7,
        );
        assert_eq!(verify(&proof), Err(DpopVerificationError::UrlMismatch));
    }

    #[test]
    fn iat_window_is_exactly_plus_minus_sixty_seconds() {
        // Границы и за ними — обе стороны, 59/60/61.
        for (offset, accepted) in [
            (-61_i64, false),
            (-60, true),
            (-59, true),
            (59, true),
            (60, true),
            (61, false),
        ] {
            let iat = NOW + offset;
            let proof = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, iat, "nonce"), 7);
            let result = verify(&proof);
            if accepted {
                assert!(result.is_ok(), "iat={offset}: {result:?}");
            } else {
                assert_eq!(
                    result,
                    Err(DpopVerificationError::IssuedAtOutOfWindow),
                    "iat={offset}"
                );
            }
        }
    }

    #[test]
    fn missing_or_blank_jti_is_rejected() {
        let missing = sign_proof(
            dpop_header(jwk(7)),
            &json!({ "htm": METHOD, "htu": URL, "iat": NOW }),
            7,
        );
        assert_eq!(verify(&missing), Err(DpopVerificationError::MissingJti));
        let blank = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, NOW, "   "), 7);
        assert_eq!(verify(&blank), Err(DpopVerificationError::MissingJti));
    }

    #[test]
    fn oversized_jti_is_rejected() {
        let jti = "a".repeat(DPOP_MAX_JTI_LEN + 1);
        let proof = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, NOW, &jti), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::JtiTooLong));
    }

    #[test]
    fn oversized_proof_is_rejected_before_parsing() {
        let header = dpop_header(jwk(7));
        let mut padded = claims(METHOD, URL, NOW, "n1");
        padded["padding"] = json!("x".repeat(DPOP_MAX_PROOF_LEN));
        let proof = sign_proof(header, &padded, 7);
        assert!(proof.len() > DPOP_MAX_PROOF_LEN);
        assert_eq!(verify(&proof), Err(DpopVerificationError::Malformed));
    }

    #[test]
    fn ath_is_required_and_must_match_the_token() {
        let hash = access_token_hash("access-token");
        let with_ath = sign_proof(
            dpop_header(jwk(7)),
            &json!({ "htm": METHOD, "htu": URL, "iat": NOW, "jti": "n1", "ath": hash }),
            7,
        );
        let verified = verify_with(&with_ath, Some("access-token"), None).expect("ath совпал");
        assert_eq!(verified.jti, "n1");

        assert_eq!(
            verify_with(&with_ath, Some("other-token"), None),
            Err(DpopVerificationError::AthMismatch)
        );

        let without_ath = valid_proof(7, "n2");
        assert_eq!(
            verify_with(&without_ath, Some("access-token"), None),
            Err(DpopVerificationError::MissingAth)
        );
        // Без access-токена `ath` не требуется.
        assert!(verify_with(&without_ath, None, None).is_ok());
    }

    #[test]
    fn expected_jkt_binding_is_enforced() {
        let proof = valid_proof(7, "n1");
        let bound = verify_with(
            &proof,
            None,
            Some("dibnthRjK92LVF9ALI7pjjahH2Xf-jkQ0SWk-N79vRA"),
        );
        assert_eq!(bound, Err(DpopVerificationError::JktMismatch));

        // Свой thumbprint принимается как ожидаемая привязка.
        let verified = verify_with(&proof, None, None).expect("jkt");
        let proof = valid_proof(7, "n2");
        assert!(verify_with(&proof, None, Some(verified.jkt.as_str())).is_ok());
    }

    #[test]
    fn replay_of_the_same_jti_is_rejected() {
        let verifier = DpopVerifier::new();
        let proof = valid_proof(7, "replay-once");
        let request = DpopProofRequest::new(&proof, METHOD, URL);
        assert!(verifier.verify_at(&request, NOW).is_ok());
        assert_eq!(
            verifier.verify_at(&request, NOW),
            Err(DpopVerificationError::Replay)
        );
    }

    #[test]
    fn same_jti_from_a_different_key_is_not_a_replay() {
        let verifier = DpopVerifier::new();
        for seed in [7_u8, 9_u8] {
            let proof = valid_proof(seed, "shared-jti");
            let request = DpopProofRequest::new(&proof, METHOD, URL);
            assert!(verifier.verify_at(&request, NOW).is_ok(), "seed={seed}");
        }
    }

    #[test]
    fn replay_cache_expiry_allows_reuse_after_ttl() {
        let verifier = DpopVerifier::new();
        let request = DpopProofRequest::new(valid_proof(7, "expiry"), METHOD, URL);
        assert!(verifier.verify_at(&request, NOW).is_ok());

        // Свежий proof с тем же `jti` в пределах TTL всё ещё replay: кэш живёт
        // дольше окна самого proof (TTL ≥ 2× окна).
        let within_ttl = NOW + DPOP_PROOF_WINDOW_SECONDS + 1;
        let fresh = DpopProofRequest::new(
            sign_proof(
                dpop_header(jwk(7)),
                &claims(METHOD, URL, within_ttl, "expiry"),
                7,
            ),
            METHOD,
            URL,
        );
        assert_eq!(
            verifier.verify_at(&fresh, within_ttl),
            Err(DpopVerificationError::Replay)
        );

        // После TTL запись удаляется и `jti` снова свободен.
        let later = NOW + DPOP_REPLAY_TTL_SECONDS + 1;
        let after_ttl = DpopProofRequest::new(
            sign_proof(
                dpop_header(jwk(7)),
                &claims(METHOD, URL, later, "expiry"),
                7,
            ),
            METHOD,
            URL,
        );
        assert!(verifier.verify_at(&after_ttl, later).is_ok());
    }

    #[test]
    fn restart_loses_the_replay_cache_so_a_proof_may_be_replayed_once() {
        // Закреплённое поведение при потере состояния (рестарт/failover): запись
        // живёт в памяти инстанса, поэтому второй инстанс принимает тот же proof.
        // Защита ограничена окном `iat` (≤ window + skew) и опирается на
        // sticky-by-jkt ingress (`token_lifecycle.md` §3), а не на Redis.
        let proof = valid_proof(7, "after-restart");
        let request = DpopProofRequest::new(&proof, METHOD, URL);
        let before_restart = DpopVerifier::new();
        assert!(before_restart.verify_at(&request, NOW).is_ok());
        assert_eq!(
            before_restart.verify_at(&request, NOW),
            Err(DpopVerificationError::Replay)
        );

        let after_restart = DpopVerifier::new();
        assert!(
            after_restart.verify_at(&request, NOW).is_ok(),
            "новый инстанс не знает о прошлом приёме — это записанное принятое поведение"
        );
    }

    #[test]
    fn global_full_evicts_the_oldest_entry_and_still_accepts() {
        // Переполнение больше не отказывает клиенту: вытесняется самая ранняя живая
        // запись (принятое следствие — её `jti` может пройти ещё раз), остальные
        // остаются защищёнными, флуд не превращается в 503 для всех.
        let verifier = DpopVerifier::with_limits(2, DPOP_REPLAY_PER_JKT_CAPACITY);
        let mut verified = Vec::new();
        for (offset, jti) in [(0_i64, "a"), (1, "b"), (2, "c")] {
            let now = NOW + offset;
            let proof = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, now, jti), 7);
            let request = DpopProofRequest::new(&proof, METHOD, URL);
            assert!(verifier.verify_at(&request, now).is_ok(), "jti={jti}");
            verified.push((jti, now));
        }
        assert_eq!(verifier.replay.len(), 2, "глобальная ёмкость соблюдена");

        // Самая ранняя запись вытеснена — её `jti` принимается ещё раз (документировано).
        let jti = verified[0].0;
        let replay_now = NOW + 3;
        let proof = sign_proof(
            dpop_header(jwk(7)),
            &claims(METHOD, URL, replay_now, jti),
            7,
        );
        assert!(
            verifier
                .verify_at(&DpopProofRequest::new(&proof, METHOD, URL), replay_now)
                .is_ok()
        );

        // Живые записи по-прежнему защищают от replay.
        let proof = sign_proof(
            dpop_header(jwk(7)),
            &claims(METHOD, URL, replay_now, verified[2].0),
            7,
        );
        assert_eq!(
            verifier.verify_at(&DpopProofRequest::new(&proof, METHOD, URL), replay_now),
            Err(DpopVerificationError::Replay),
            "последняя запись не должна быть вытеснена"
        );
    }

    #[test]
    fn per_jkt_cap_limits_one_key() {
        let verifier = DpopVerifier::with_limits(100, 2);
        for (offset, jti) in [(0_i64, "a"), (1, "b"), (2, "c")] {
            let now = NOW + offset;
            let proof = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, now, jti), 7);
            assert!(
                verifier
                    .verify_at(&DpopProofRequest::new(&proof, METHOD, URL), now)
                    .is_ok(),
                "jti={jti}"
            );
        }
        // На один `jkt` — не больше двух живых записей.
        assert_eq!(verifier.replay.len(), 2);

        let other_now = NOW + 3;
        // Другой ключ не пострадал: его вставка не вытесняет записи первого.
        let other = sign_proof(dpop_header(jwk(9)), &claims(METHOD, URL, other_now, "a"), 9);
        assert!(
            verifier
                .verify_at(&DpopProofRequest::new(&other, METHOD, URL), other_now)
                .is_ok()
        );
        assert_eq!(verifier.replay.len(), 3);

        // У первого ключа вытеснена самая ранняя запись, свежая — защищена.
        let stale = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, other_now, "a"), 7);
        assert!(
            verifier
                .verify_at(&DpopProofRequest::new(&stale, METHOD, URL), other_now)
                .is_ok(),
            "вытесненный per-jkt запись может пройти один раз"
        );
        let fresh = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, other_now, "c"), 7);
        assert_eq!(
            verifier.verify_at(&DpopProofRequest::new(&fresh, METHOD, URL), other_now),
            Err(DpopVerificationError::Replay)
        );
    }

    #[test]
    fn flood_of_distinct_keys_never_fails_closed() {
        // Флуд разными ключами не должен превращать edge в 503: кэш вытесняет старые
        // записи и продолжает принимать новые.
        let verifier = DpopVerifier::with_limits(4, DPOP_REPLAY_PER_JKT_CAPACITY);
        for seed in 1_u8..=12 {
            let now = NOW + i64::from(seed);
            let proof = sign_proof(
                dpop_header(jwk(seed)),
                &claims(METHOD, URL, now, "flood"),
                seed,
            );
            assert!(
                verifier
                    .verify_at(&DpopProofRequest::new(&proof, METHOD, URL), now)
                    .is_ok(),
                "seed={seed}"
            );
        }
        assert!(verifier.replay.len() <= 4);
    }

    #[test]
    fn poisoned_replay_cache_still_fails_closed() {
        let cache = DpopReplayCache::default();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = cache.lock().expect("lock");
            panic!("poison the replay cache");
        }));
        assert!(poisoned.is_err());
        assert_eq!(
            cache.check_and_insert_at("jkt", "jti", NOW),
            Err(DpopVerificationError::CacheUnavailable),
            "непригодный кэш — 503, а не приём без replay-защиты"
        );
    }

    #[test]
    fn expired_entries_are_reclaimed_before_live_eviction() {
        // Capacity 3, две истёкшие записи и одна живая: при вставке четвёртой reclaim
        // истёкших должен удалить обе, а не вытеснить одну живую. Без reclaim в кэше
        // осталось бы 3 записи (две истёкшие + новая), с reclaim — 2 (живая + новая).
        let verifier = DpopVerifier::with_capacity(3);
        for jti in ["a", "b"] {
            let proof = valid_proof(7, jti);
            assert!(
                verifier
                    .verify_at(&DpopProofRequest::new(&proof, METHOD, URL), NOW)
                    .is_ok(),
                "jti={jti}"
            );
        }
        let live_at = NOW + 10;
        let live = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, live_at, "c"), 7);
        assert!(
            verifier
                .verify_at(&DpopProofRequest::new(&live, METHOD, URL), live_at)
                .is_ok()
        );

        let after_ttl = NOW + DPOP_REPLAY_TTL_SECONDS + 1;
        let fresh = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, after_ttl, "d"), 7);
        assert!(
            verifier
                .verify_at(&DpopProofRequest::new(&fresh, METHOD, URL), after_ttl)
                .is_ok()
        );

        assert_eq!(
            verifier.replay.len(),
            2,
            "истёкшие записи удалены, живая сохранена"
        );
        let live_again = sign_proof(dpop_header(jwk(7)), &claims(METHOD, URL, live_at, "c"), 7);
        assert_eq!(
            verifier.verify_at(
                &DpopProofRequest::new(&live_again, METHOD, URL),
                live_at + 1
            ),
            Err(DpopVerificationError::Replay),
            "живая запись не вытеснена"
        );
    }

    #[test]
    fn wrong_typ_alg_and_curve_are_rejected() {
        let mut header = dpop_header(jwk(7));
        header["typ"] = json!("JWT");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::UnsupportedType));

        let mut header = dpop_header(jwk(7));
        header["alg"] = json!("HS256");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(
            verify(&proof),
            Err(DpopVerificationError::UnsupportedAlgorithm)
        );

        let mut header = dpop_header(jwk(7));
        header["alg"] = json!("none");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(
            verify(&proof),
            Err(DpopVerificationError::UnsupportedAlgorithm)
        );

        let mut header = dpop_header(jwk(7));
        header["jwk"]["crv"] = json!("P-384");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::UnsupportedCurve));

        let mut header = dpop_header(json!({ "kty": "oct", "k": "c2VjcmV0" }));
        header["alg"] = json!("HS256");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        // Кривая проверяется после алгоритма: симметричный ключ отсекается раньше.
        assert_eq!(
            verify(&proof),
            Err(DpopVerificationError::UnsupportedAlgorithm)
        );
    }

    #[test]
    fn symmetric_jwk_with_ec_alg_is_rejected_by_curve() {
        let mut header = dpop_header(json!({ "kty": "oct", "k": "c2VjcmV0" }));
        header["alg"] = json!("ES256");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::UnsupportedCurve));
    }

    #[test]
    fn private_key_material_in_jwk_is_rejected() {
        let mut header = dpop_header(jwk(7));
        header["jwk"]["d"] = json!("cHJpdmF0ZS1rZXk");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::InvalidPublicKey));
    }

    #[test]
    fn off_curve_point_and_broken_shapes_are_rejected() {
        let mut header = dpop_header(jwk(7));
        header["jwk"]["y"] = json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::InvalidPublicKey));

        let mut header = dpop_header(jwk(7));
        header["jwk"]["x"] = json!("AAAA");
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::InvalidPublicKey));

        let header = json!({ "typ": "dpop+jwt", "alg": "ES256" });
        let proof = sign_proof(header, &claims(METHOD, URL, NOW, "n1"), 7);
        assert_eq!(verify(&proof), Err(DpopVerificationError::InvalidPublicKey));
    }

    #[test]
    fn unsigned_or_tampered_proof_is_rejected_by_signature() {
        let proof = valid_proof(7, "n1");
        let mut parts: Vec<&str> = proof.split('.').collect();
        parts[2] = "";
        assert_eq!(
            verify(&parts.join(".")),
            Err(DpopVerificationError::Malformed),
            "empty signature part"
        );

        let mut parts: Vec<String> = proof.split('.').map(str::to_string).collect();
        parts[1] = URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(&claims(METHOD, URL, NOW, "tampered")).expect("claims"));
        assert_eq!(
            verify(&parts.join(".")),
            Err(DpopVerificationError::SignatureMismatch)
        );

        // Подпись чужим ключом.
        let other = sign_proof(dpop_header(jwk(9)), &claims(METHOD, URL, NOW, "n1"), 9);
        let mut parts: Vec<String> = proof.split('.').map(str::to_string).collect();
        parts[2] = other.split('.').nth(2).expect("signature").to_string();
        assert_eq!(
            verify(&parts.join(".")),
            Err(DpopVerificationError::SignatureMismatch)
        );
    }

    #[test]
    fn malformed_compact_serialization_is_rejected() {
        for proof in ["", "a.b", "a.b.c.d", "a.b.c"] {
            assert_eq!(
                verify(proof),
                Err(DpopVerificationError::Malformed),
                "{proof:?}"
            );
        }
        // Strict base64url: padding в любой части запрещён.
        let proof = valid_proof(7, "n1");
        let mut parts: Vec<String> = proof.split('.').map(str::to_string).collect();
        parts[0] = format!("{}=", parts[0]);
        assert_eq!(
            verify(&parts.join(".")),
            Err(DpopVerificationError::Malformed),
            "padded header"
        );
    }

    #[test]
    fn htu_normalization_ignores_query_fragment_case_and_default_port() {
        assert_eq!(
            normalize_htu("HTTPS://API.Flora-S.net:443/api/feed?page=2#top").as_deref(),
            Some("https://api.flora-s.net/api/feed")
        );
        assert_eq!(
            normalize_htu("http://localhost:8080/x?y=1").as_deref(),
            Some("http://localhost:8080/x")
        );
        assert_eq!(
            normalize_htu("https://api.flora-s.net").as_deref(),
            Some("https://api.flora-s.net/")
        );
        assert_eq!(normalize_htu("/api/feed"), None);
        assert_eq!(normalize_htu("not a url"), None);
        assert_eq!(normalize_htu("https://user:pass@host/x"), None);
        assert_eq!(normalize_htu("ftp://host/x"), None);
    }

    #[test]
    fn htu_with_query_or_default_port_still_matches_the_request_url() {
        for htu in [
            "https://api.flora-s.net/api/feed?page=2",
            "https://api.flora-s.net:443/api/feed",
            "https://API.FLORA-S.NET/api/feed#frag",
        ] {
            let proof = sign_proof(dpop_header(jwk(7)), &claims(METHOD, htu, NOW, "n1"), 7);
            assert!(verify(&proof).is_ok(), "htu={htu}");
        }
    }

    #[test]
    fn cache_prune_and_len_are_observable() {
        let cache = DpopReplayCache::new(4, 60);
        assert!(cache.is_empty());
        assert!(cache.check_and_insert_at("jkt", "a", NOW).is_ok());
        assert_eq!(cache.len(), 1);
        cache.prune_expired_at(NOW + 61);
        assert_eq!(cache.len(), 0);
    }
}
