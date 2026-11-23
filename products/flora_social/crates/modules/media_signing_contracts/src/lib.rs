//! Контракты подписи media — общие DTO sign request/response (`documents/media/signed_urls.md` §3, §4, §4.1)
//! и URL/claims-слой (§2, §3, §7) в [`url`]: canonical string,
//! TTL/scope/owner правила и разбор подписанного URL.
//!
//! Крейт задаёт только wire-форму и политику claims: ни ключевого материала, ни алгоритма подписи, ни I/O.
//! `sig` — opaque base64url-слот; подписывает и проверяет его владелец ключа.
//! Подписывает media-owning модуль: `flora-content` — general media, `flora-messaging` —
//! chat attachments. Каждый модуль владеет своим KMS key ring и `kid` namespace
//! (`content:<id>` / `messaging:<id>`); cross-module signing delegation запрещена.
//!
//! Value-констрейнты (`minLength`, `minimum`/`maximum`) продублированы в serde-десериализации:
//! `artifacts/contracts/media-signing/media_signing.schema.json` — SoT формы, и DTO обязаны
//! отвергать те же документы, что и схема.

use serde::de::{Deserializer, Error as DeError};
use serde::{Deserialize, Serialize};

pub mod url;

pub use url::{
    MEDIA_PUBLIC_URL_MAX_TTL_SECONDS, MEDIA_URL_CLOCK_SKEW_SECONDS, MEDIA_URL_PATH_PREFIX,
    MEDIA_USER_URL_MAX_TTL_SECONDS, MediaUrl, MediaUrlClaims, MediaUrlError,
    validate_media_sign_batch, validate_media_sign_response,
};

/// Контрактный максимум TTL signed URL (`signed_urls.md` §2): `scope=public` — до 3600 s.
/// Для `scope=user` модуль-владелец дополнительно ограничивает issuance 300 s.
pub const MEDIA_SIGN_MAX_TTL_SECONDS: u32 = 3600;

/// `scope` signed URL (`signed_urls.md` §2): `public` — публичный media, `user` — приватный.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaSignScope {
    Public,
    User,
}

/// Модуль-владелец media (`signed_urls.md` §3): выбирает KMS key ring и `kid` namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaOwnerModule {
    Content,
    Messaging,
}

/// Один sign-запрос: opaque `media_id`, scope и запрошенный TTL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaSignRequest {
    /// Opaque id владельца; не путь и не URL (`signed_urls.md` §2). Префикс `cnt_`/`msg_`
    /// выбирает подписывающий модуль — `flora-api` не угадывает владельца.
    #[serde(deserialize_with = "deserialize_non_empty")]
    pub media_id: String,
    pub scope: MediaSignScope,
    /// TTL в секундах; контрактный максимум — 3600, 0 отклоняется.
    #[serde(deserialize_with = "deserialize_ttl_seconds")]
    pub ttl_seconds: u32,
}

/// Один sign-ответ: готовый URL, `kid`, владелец и `exp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaSignResponse {
    /// Signed URL вида `/m/<media_id>?exp=…&kid=…&scope=…&uid=…&sig=…` (`signed_urls.md` §2);
    /// токенов авторизации не содержит.
    #[serde(deserialize_with = "deserialize_non_empty")]
    pub url: String,
    /// Id signing key модуля-владельца; глобально уникален и namespaced (`content:<id>`).
    #[serde(deserialize_with = "deserialize_non_empty")]
    pub kid: String,
    /// Модуль, которому принадлежит `kid`; media origin проверяет пару `kid`/`owner_module`.
    pub owner_module: MediaOwnerModule,
    /// Истечение URL, unix seconds; истёкший `exp` отклоняется media origin.
    pub exp: i64,
}

/// Batch sign для list/feed (`signed_urls.md` §4): один sign-запрос на каждый media id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaSignBatchRequest {
    pub items: Vec<MediaSignRequest>,
}

/// Batch sign ответ; порядок `items` совпадает с порядком запроса (иного correlation id нет).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaSignBatchResponse {
    pub items: Vec<MediaSignResponse>,
}

fn deserialize_non_empty<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    if value.is_empty() {
        return Err(DeError::custom("must not be empty"));
    }
    Ok(value)
}

fn deserialize_ttl_seconds<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = u32::deserialize(deserializer)?;
    if value == 0 || value > MEDIA_SIGN_MAX_TTL_SECONDS {
        return Err(DeError::custom(format!(
            "ttlSeconds must be between 1 and {MEDIA_SIGN_MAX_TTL_SECONDS}"
        )));
    }
    Ok(value)
}
