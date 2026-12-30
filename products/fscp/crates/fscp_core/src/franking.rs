//! FSCP-FRANK — слепая квитанция и криптографическое ядро жалобы
//! (`documents/security/franking.md` §4.1–§4.4).
//!
//! Kernel без sqlx/axum/I/O: отправитель собирает `commitInput` и `frankTag`
//! (HMAC-SHA-256), сервер подписывает `receiptPayload` (Ed25519), жюри проверяет
//! весь кортеж — commitment, тег и подпись квитанции. Клиентская обвязка
//! (disclosure, wrap, bundle) живёт в `fscp-crypto::franking` и вызывает эти
//! функции, а не переписывает их.
//!
//! Порядок проверки зафиксирован TS-эталоном (`products/fscp/ts/src/franking.ts`):
//! сначала HMAC над пересобранным `commitInput`, затем подпись над пересобранным
//! `receiptPayload`. Метаданные квитанции не принимаются на веру — подмена
//! `messageUuid`, участника или времени ломает подпись сервера.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hmac::digest::Key;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::FLORA_NAMESPACE_DNS_SCOPE;

/// Домен `commitInput` — байт-в-байт с TS (`FSCP_FRANKING_CONTEXT_V1`).
pub const FSCP_FRANKING_CONTEXT_V1: &str = "flora.fscp.franking.v1";
/// Домен подписываемой квитанции — байт-в-байт с TS (`FSCP_FRANKING_RECEIPT_CONTEXT_V1`).
pub const FSCP_FRANKING_RECEIPT_CONTEXT_V1: &str = "flora.fscp.franking-receipt.v1";
/// `frankingKey` — ровно 32 случайных байта на сообщение (§4.1).
pub const FSCP_FRANKING_KEY_BYTES: usize = 32;
/// `frankTag` — HMAC-SHA-256 (§4.1).
pub const FSCP_FRANK_TAG_BYTES: usize = 32;
/// `crypto_sign_BYTES` — подпись серверной квитанции (§4.3).
pub const FSCP_FRANK_RECEIPT_SIGNATURE_BYTES: usize = 64;

type HmacSha256 = Hmac<Sha256>;

/// Контекст `commitInput` (§4.1): UUID канонизируются в нижний регистр,
/// `createdAt` копируется байт-в-байт из конверта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrankCommitContextV1 {
    pub conversation_uuid: Uuid,
    pub message_uuid: Uuid,
    pub sender_user_uuid: Uuid,
    pub sender_device_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    /// RFC3339 UTC из конверта (`createdAt`) — без нормализации.
    pub created_at: String,
}

/// Строка коммита (§4.1): контекст + `base64url(SHA-256(plaintextUtf8))`.
#[must_use]
pub fn frank_commit_input_v1(ctx: &FrankCommitContextV1, plaintext_utf8: &[u8]) -> String {
    [
        String::from(FSCP_FRANKING_CONTEXT_V1),
        ctx.conversation_uuid.to_string(),
        ctx.message_uuid.to_string(),
        ctx.sender_user_uuid.to_string(),
        ctx.sender_device_uuid.to_string(),
        ctx.receiver_user_uuid.to_string(),
        ctx.created_at.clone(),
        URL_SAFE_NO_PAD.encode(Sha256::digest(plaintext_utf8)),
    ]
    .join(" | ")
}

/// `frankTag = HMAC-SHA-256(frankingKey, commitInputUtf8)` (§4.1).
#[must_use]
pub fn frank_tag_v1(
    franking_key: &[u8; FSCP_FRANKING_KEY_BYTES],
    commit_input_utf8: &str,
) -> [u8; FSCP_FRANK_TAG_BYTES] {
    let mut mac = hmac_sha256(franking_key);
    mac.update(commit_input_utf8.as_bytes());
    mac.finalize().into_bytes().into()
}

/// HMAC-SHA-256 с ключом, дополненным нулями до блока SHA-256.
///
/// `Mac::new` принимает ключ фиксированного размера и не возвращает `Result`:
/// ветки паники на пути ключа нет. `new_from_slice` дал бы тот же тег, но с
/// `Result`, недостижимую ошибку которого пришлось бы глушить.
fn hmac_sha256(franking_key: &[u8; FSCP_FRANKING_KEY_BYTES]) -> HmacSha256 {
    let mut key = Key::<HmacSha256>::default();
    key[..FSCP_FRANKING_KEY_BYTES].copy_from_slice(franking_key);
    let mac = <HmacSha256 as Mac>::new(&key);
    key.as_mut_slice().fill(0);
    mac
}

#[derive(Debug, Clone)]
pub struct FrankReceiptContextV1 {
    pub frank_tag_base64_url: String,
    pub message_uuid: Uuid,
    pub conversation_uuid: Uuid,
    pub sender_user_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    /// RFC3339 UTC, миллисекунды — байт-в-байт в payload.
    pub server_received_at: String,
}

/// Подписываемый `receiptPayload` (§4.3).
#[must_use]
pub fn frank_receipt_payload_v1(ctx: &FrankReceiptContextV1) -> String {
    [
        FSCP_FRANKING_RECEIPT_CONTEXT_V1,
        ctx.frank_tag_base64_url.as_str(),
        &ctx.message_uuid.to_string().to_lowercase(),
        &ctx.conversation_uuid.to_string().to_lowercase(),
        &ctx.sender_user_uuid.to_string().to_lowercase(),
        &ctx.receiver_user_uuid.to_string().to_lowercase(),
        ctx.server_received_at.as_str(),
    ]
    .join(" | ")
}

/// Кортеж жалобы для полной проверки жюри (§4.4).
#[derive(Debug, Clone, Copy)]
pub struct FrankComplaintV1<'a> {
    /// `commitInput` собирается из этих метаданных и `plaintext_utf8`.
    pub commit: &'a FrankCommitContextV1,
    /// Ровно те байты, что были зашифрованы в тело (включая `pad`).
    pub plaintext_utf8: &'a [u8],
    /// Per-message ключ жалобщика.
    pub franking_key: &'a [u8; FSCP_FRANKING_KEY_BYTES],
    /// Тег из конверта.
    pub frank_tag: &'a [u8; FSCP_FRANK_TAG_BYTES],
    /// Подпись серверной квитанции.
    pub receipt_signature: &'a [u8; FSCP_FRANK_RECEIPT_SIGNATURE_BYTES],
    /// Время приёма из квитанции (входит только в `receiptPayload`).
    pub server_received_at: &'a str,
}

/// Вердикт жюри (§4.4). `Verified` возвращает пересобранные строки — их можно
/// показать ревьюеру, не собирая заново.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrankVerificationV1 {
    Verified {
        commit_input_utf8: String,
        receipt_payload_utf8: String,
    },
    CommitMismatch,
    ReceiptSignatureInvalid,
}

impl FrankVerificationV1 {
    /// Прошла ли жалоба обе проверки.
    #[must_use]
    pub fn is_verified(&self) -> bool {
        matches!(self, Self::Verified { .. })
    }
}

/// Полная проверка жалобы (§4.4), порядок шагов — как в TS.
///
/// Шаг 1: `plaintext` → `commitInput` → `HMAC == frankTag` (сравнение
/// constant-time внутри `Mac::verify_slice`). Шаги 2–3: подпись сервера над
/// `receiptPayload`, пересобранным из кортежа, — поэтому расхождение метаданных
/// ловится подписью, а не отдельным сравнением полей.
#[must_use]
pub fn verify_franked_message_v1(
    complaint: &FrankComplaintV1<'_>,
    server_franking_public_key: &[u8; 32],
) -> FrankVerificationV1 {
    let commit_input_utf8 = frank_commit_input_v1(complaint.commit, complaint.plaintext_utf8);
    if !frank_tag_matches(
        complaint.franking_key,
        &commit_input_utf8,
        complaint.frank_tag,
    ) {
        return FrankVerificationV1::CommitMismatch;
    }

    let receipt_payload_utf8 = frank_receipt_payload_v1(&FrankReceiptContextV1 {
        frank_tag_base64_url: URL_SAFE_NO_PAD.encode(complaint.frank_tag),
        message_uuid: complaint.commit.message_uuid,
        conversation_uuid: complaint.commit.conversation_uuid,
        sender_user_uuid: complaint.commit.sender_user_uuid,
        receiver_user_uuid: complaint.commit.receiver_user_uuid,
        server_received_at: complaint.server_received_at.to_string(),
    });
    if !verify_frank_receipt(
        server_franking_public_key,
        &receipt_payload_utf8,
        complaint.receipt_signature,
    ) {
        return FrankVerificationV1::ReceiptSignatureInvalid;
    }

    FrankVerificationV1::Verified {
        commit_input_utf8,
        receipt_payload_utf8,
    }
}

fn frank_tag_matches(
    franking_key: &[u8; FSCP_FRANKING_KEY_BYTES],
    commit_input_utf8: &str,
    expected: &[u8; FSCP_FRANK_TAG_BYTES],
) -> bool {
    let mut mac = hmac_sha256(franking_key);
    mac.update(commit_input_utf8.as_bytes());
    mac.verify_slice(expected).is_ok()
}

pub fn franking_public_key(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

pub fn server_franking_key_id(public_key: &[u8; 32]) -> Uuid {
    Uuid::new_v5(&FLORA_NAMESPACE_DNS_SCOPE, public_key)
}

pub fn sign_frank_receipt(
    seed: &[u8; 32],
    payload_utf8: &str,
) -> [u8; FSCP_FRANK_RECEIPT_SIGNATURE_BYTES] {
    SigningKey::from_bytes(seed)
        .sign(payload_utf8.as_bytes())
        .to_bytes()
}

pub fn verify_frank_receipt(
    public_key: &[u8; 32],
    payload_utf8: &str,
    signature: &[u8; FSCP_FRANK_RECEIPT_SIGNATURE_BYTES],
) -> bool {
    let Ok(vk) = VerifyingKey::from_bytes(public_key) else {
        return false;
    };
    vk.verify(payload_utf8.as_bytes(), &Signature::from_bytes(signature))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRANKING_VECTOR: &str =
        include_str!("../../../../../documents/test-vectors/franking-v1.json");
    const FRANKING_WIRE_VECTOR: &str =
        include_str!("../../../../../documents/test-vectors/fscp-franking-wire-v1_1.json");

    fn vector(source: &str) -> serde_json::Value {
        serde_json::from_str(source).expect("checked-in vector is valid JSON")
    }

    fn b64u(value: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD
            .decode(value)
            .unwrap_or_else(|_| panic!("vector value is base64url: {value}"))
    }

    fn b64u_array<const N: usize>(value: &str) -> [u8; N] {
        b64u(value)
            .try_into()
            .unwrap_or_else(|_| panic!("vector value has the expected length: {value}"))
    }

    fn s<'a>(value: &'a serde_json::Value, key: &str) -> &'a str {
        value[key]
            .as_str()
            .unwrap_or_else(|| panic!("no string field {key}"))
    }

    fn uuid(value: &str) -> Uuid {
        Uuid::parse_str(value).expect("vector uuid")
    }

    fn golden_commit(vector: &serde_json::Value) -> FrankCommitContextV1 {
        let uuids = &vector["uuids"];
        FrankCommitContextV1 {
            conversation_uuid: uuid(s(uuids, "conversationUuid")),
            message_uuid: uuid(s(uuids, "messageUuid")),
            sender_user_uuid: uuid(s(uuids, "senderUserUuid")),
            sender_device_uuid: uuid(s(uuids, "senderDeviceUuid")),
            receiver_user_uuid: uuid(s(uuids, "receiverUserUuid")),
            created_at: s(vector, "createdAt").to_string(),
        }
    }

    #[test]
    fn receipt_payload_and_signature_match_golden() {
        let v = vector(FRANKING_VECTOR);
        let uuids = &v["uuids"];
        let ctx = FrankReceiptContextV1 {
            frank_tag_base64_url: s(&v, "frankTagBase64Url").to_string(),
            message_uuid: uuid(s(uuids, "messageUuid")),
            conversation_uuid: uuid(s(uuids, "conversationUuid")),
            sender_user_uuid: uuid(s(uuids, "senderUserUuid")),
            receiver_user_uuid: uuid(s(uuids, "receiverUserUuid")),
            server_received_at: s(&v["receipt"], "serverReceivedAt").to_string(),
        };
        let payload = frank_receipt_payload_v1(&ctx);
        assert_eq!(payload, s(&v, "receiptPayloadUtf8"));

        let seed = b64u_array::<32>(s(&v["server"], "frankingSigningSeedBase64Url"));
        let pk = franking_public_key(&seed);
        assert_eq!(
            URL_SAFE_NO_PAD.encode(pk),
            s(&v["server"], "frankingPublicKeyBase64Url")
        );
        let sig = sign_frank_receipt(&seed, &payload);
        assert_eq!(
            URL_SAFE_NO_PAD.encode(sig),
            s(&v["receipt"], "signatureBase64Url")
        );
        assert!(verify_frank_receipt(&pk, &payload, &sig));
        let tampered = b64u_array::<64>(s(&v["negatives"][2], "receiptSignatureBase64Url"));
        assert!(!verify_frank_receipt(&pk, &payload, &tampered));
    }

    #[test]
    fn commit_input_and_tag_match_franking_v1() {
        let v = vector(FRANKING_VECTOR);
        let commit = golden_commit(&v);
        let commit_input = frank_commit_input_v1(&commit, s(&v, "plaintextUtf8").as_bytes());

        assert_eq!(commit_input, s(&v, "commitInputUtf8"));
        assert!(commit_input.contains(s(&v, "plaintextSha256Base64Url")));

        let franking_key = b64u_array::<32>(s(&v, "frankingKeyBase64Url"));
        let tag = frank_tag_v1(&franking_key, &commit_input);
        assert_eq!(URL_SAFE_NO_PAD.encode(tag), s(&v, "frankTagBase64Url"));
    }

    #[test]
    fn commit_input_and_tag_match_algorithm_a_of_the_wire_vector() {
        let v = vector(FRANKING_WIRE_VECTOR);
        let inputs = &v["deterministicAlgorithmA"]["inputs"];
        let expected = &v["deterministicAlgorithmA"]["expected"];
        let commit = &inputs["commit"];
        let context = FrankCommitContextV1 {
            conversation_uuid: uuid(s(commit, "conversationUuid")),
            message_uuid: uuid(s(commit, "messageUuid")),
            sender_user_uuid: uuid(s(commit, "senderUserUuid")),
            sender_device_uuid: uuid(s(commit, "senderDeviceUuid")),
            receiver_user_uuid: uuid(s(commit, "receiverUserUuid")),
            created_at: s(commit, "createdAt").to_string(),
        };

        let commit_input = frank_commit_input_v1(&context, s(inputs, "plaintextUtf8").as_bytes());
        assert_eq!(commit_input, s(expected, "commitInputUtf8"));

        let franking_key = b64u_array::<32>(s(inputs, "frankingKeyBase64Url"));
        assert_eq!(
            URL_SAFE_NO_PAD.encode(frank_tag_v1(&franking_key, &commit_input)),
            s(expected, "frankTagBase64Url")
        );
    }

    #[test]
    fn jury_verification_passes_the_golden_complaint() {
        let v = vector(FRANKING_VECTOR);
        let commit = golden_commit(&v);
        let franking_key = b64u_array::<32>(s(&v, "frankingKeyBase64Url"));
        let frank_tag = b64u_array::<32>(s(&v, "frankTagBase64Url"));
        let signature = b64u_array::<64>(s(&v["receipt"], "signatureBase64Url"));
        let server_public_key = b64u_array::<32>(s(&v["server"], "frankingPublicKeyBase64Url"));
        let plaintext = s(&v, "plaintextUtf8").as_bytes();

        let verdict = verify_franked_message_v1(
            &FrankComplaintV1 {
                commit: &commit,
                plaintext_utf8: plaintext,
                franking_key: &franking_key,
                frank_tag: &frank_tag,
                receipt_signature: &signature,
                server_received_at: s(&v["receipt"], "serverReceivedAt"),
            },
            &server_public_key,
        );

        match verdict {
            FrankVerificationV1::Verified {
                commit_input_utf8,
                receipt_payload_utf8,
            } => {
                assert_eq!(commit_input_utf8, s(&v, "commitInputUtf8"));
                assert_eq!(receipt_payload_utf8, s(&v, "receiptPayloadUtf8"));
            }
            other => panic!("golden complaint must verify, got {other:?}"),
        }
    }

    #[test]
    fn jury_verification_reproduces_the_declared_negative_reasons() {
        let v = vector(FRANKING_VECTOR);
        let base_commit = golden_commit(&v);
        let base_key = b64u_array::<32>(s(&v, "frankingKeyBase64Url"));
        let base_tag = b64u_array::<32>(s(&v, "frankTagBase64Url"));
        let base_signature = b64u_array::<64>(s(&v["receipt"], "signatureBase64Url"));
        let server_public_key = b64u_array::<32>(s(&v["server"], "frankingPublicKeyBase64Url"));
        let base_plaintext = s(&v, "plaintextUtf8").as_bytes();
        let base_received_at = s(&v["receipt"], "serverReceivedAt");

        let negatives = v["negatives"].as_array().expect("negatives array");
        for negative in negatives {
            let case_id = s(negative, "caseId");
            let mut commit = base_commit.clone();
            if let Some(message_uuid) = negative["messageUuid"].as_str() {
                commit.message_uuid = uuid(message_uuid);
            }
            let plaintext = negative["plaintextUtf8"].as_str().map_or_else(
                || base_plaintext.to_vec(),
                |value| value.as_bytes().to_vec(),
            );
            let franking_key = negative["frankingKeyBase64Url"]
                .as_str()
                .map_or(base_key, b64u_array::<32>);
            let signature = negative["receiptSignatureBase64Url"]
                .as_str()
                .map_or(base_signature, b64u_array::<64>);
            let received_at = negative["serverReceivedAt"]
                .as_str()
                .unwrap_or(base_received_at);

            let verdict = verify_franked_message_v1(
                &FrankComplaintV1 {
                    commit: &commit,
                    plaintext_utf8: &plaintext,
                    franking_key: &franking_key,
                    frank_tag: &base_tag,
                    receipt_signature: &signature,
                    server_received_at: received_at,
                },
                &server_public_key,
            );

            let expected = match s(negative, "expectedFailure") {
                "commit-mismatch" => FrankVerificationV1::CommitMismatch,
                "receipt-signature-invalid" => FrankVerificationV1::ReceiptSignatureInvalid,
                other => panic!("undeclared negative reason {other}"),
            };
            assert_eq!(verdict, expected, "negative {case_id}");
        }
    }
}
