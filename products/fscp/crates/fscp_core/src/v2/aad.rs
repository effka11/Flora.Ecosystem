//! FCS-2 AAD and signature preimages (`fscp_v2.md` §6.3, §6.4, §8).
//!
//! Byte-exact builders for the DM envelope: the body line, the per-recipient
//! key-wrap line and the hybrid-signature preimage. The separator is the
//! literal `" | "`; UUIDs enter lowercase (envelope validation enforces that),
//! `createdAt` is copied verbatim and `frank:` is either
//! `frank:<base64url-tag>` or the literal `frank:-`.
//!
//! These functions format bytes; they do not validate their inputs. Callers
//! must pass an already validated envelope ([`super::envelope`]) or builder
//! inputs.

/// Body AAD domain (`fscp_v2.md` §6.3).
pub const MESSAGE_BODY_AAD_DOMAIN_V2: &str = "flora.messaging.message.v2";
/// Recipient key-wrap AAD domain (`fscp_v2.md` §6.3).
pub const RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V2: &str = "flora.messaging.recipient-key-envelope.v2";
/// Envelope signature domain (`fscp_v2.md` §6.4).
pub const ENVELOPE_SIGNATURE_DOMAIN_V2: &str = "flora.messaging.envelope-signature.v2";
/// Field separator of every FCS-2 AAD/preimage line.
pub const AAD_SEPARATOR_V2: &str = " | ";
/// Frank line without a tag (`fscp_v2.md` §6.3: no intermediate forms).
pub const FRANK_FIELD_ABSENT_V2: &str = "frank:-";

/// Fields of the message body AAD line (§6.3).
#[derive(Debug, Clone, Copy)]
pub struct MessageBodyAadInputV2<'a> {
    /// Envelope `conversationUuid`.
    pub conversation_uuid: &'a str,
    /// Envelope `keyEpochId` (the sender's primary epoch).
    pub key_epoch_id: &'a str,
    /// Envelope `messageUuid`.
    pub message_uuid: &'a str,
    /// Envelope `messageKeyId`.
    pub message_key_id: &'a str,
    /// Envelope `senderUserUuid`.
    pub sender_user_uuid: &'a str,
    /// Envelope `senderDeviceUuid`.
    pub sender_device_uuid: &'a str,
    /// Envelope `createdAt`, copied exactly as on the wire.
    pub created_at: &'a str,
    /// Base64url frank tag, or `None` for `frank:-`.
    pub frank_tag_base64_url: Option<&'a str>,
}

/// Fields of one recipient key-wrap AAD line (§6.3).
#[derive(Debug, Clone, Copy)]
pub struct RecipientKeyEnvelopeAadInputV2<'a> {
    /// Envelope `conversationUuid`.
    pub conversation_uuid: &'a str,
    /// Envelope `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// Envelope `messageUuid`.
    pub message_uuid: &'a str,
    /// Envelope `messageKeyId`.
    pub message_key_id: &'a str,
    /// Envelope `senderUserUuid`.
    pub sender_user_uuid: &'a str,
    /// Envelope `senderDeviceUuid`.
    pub sender_device_uuid: &'a str,
    /// Recipient `userUuid`.
    pub recipient_user_uuid: &'a str,
    /// Recipient `deviceUuid`.
    pub recipient_device_uuid: &'a str,
    /// Recipient `recipientDeviceKeyId`.
    pub recipient_device_key_id: &'a str,
    /// `ratchetHeader.sessionIdBase64Url`.
    pub session_id_base64_url: &'a str,
    /// `ratchetHeader.dhPublicBase64Url`.
    pub dh_public_base64_url: &'a str,
    /// `ratchetHeader.pn`.
    pub pn: u32,
    /// `ratchetHeader.n`.
    pub n: u32,
    /// Base64url frank tag, or `None` for `frank:-`.
    pub frank_tag_base64_url: Option<&'a str>,
}

/// `frank:<tag>` or `frank:-`.
#[must_use]
pub fn frank_field_v2(tag_base64_url: Option<&str>) -> String {
    match tag_base64_url {
        Some(tag) => format!("frank:{tag}"),
        None => FRANK_FIELD_ABSENT_V2.to_string(),
    }
}

/// Body AAD line (§6.3):
///
/// ```text
/// flora.messaging.message.v2 | conversationUuid | keyEpochId | messageUuid |
/// messageKeyId | senderUserUuid | senderDeviceUuid | createdAt | FCS-2 | frank:…
/// ```
#[must_use]
pub fn message_body_aad_v2(input: &MessageBodyAadInputV2<'_>) -> String {
    let frank = frank_field_v2(input.frank_tag_base64_url);
    let fields = [
        MESSAGE_BODY_AAD_DOMAIN_V2,
        input.conversation_uuid,
        input.key_epoch_id,
        input.message_uuid,
        input.message_key_id,
        input.sender_user_uuid,
        input.sender_device_uuid,
        input.created_at,
        "FCS-2",
        frank.as_str(),
    ];
    fields.join(AAD_SEPARATOR_V2)
}

/// Recipient key-wrap AAD line (§6.3):
///
/// ```text
/// flora.messaging.recipient-key-envelope.v2 | conversationUuid | keyEpochId |
/// messageUuid | messageKeyId | senderUserUuid | senderDeviceUuid |
/// recipientUserUuid | recipientDeviceUuid | recipientDeviceKeyId | sessionId |
/// dhPublic | pn | n | frank:…
/// ```
#[must_use]
pub fn recipient_key_envelope_aad_v2(input: &RecipientKeyEnvelopeAadInputV2<'_>) -> String {
    let frank = frank_field_v2(input.frank_tag_base64_url);
    let pn = input.pn.to_string();
    let n = input.n.to_string();
    let fields = [
        RECIPIENT_KEY_ENVELOPE_AAD_DOMAIN_V2,
        input.conversation_uuid,
        input.key_epoch_id,
        input.message_uuid,
        input.message_key_id,
        input.sender_user_uuid,
        input.sender_device_uuid,
        input.recipient_user_uuid,
        input.recipient_device_uuid,
        input.recipient_device_key_id,
        input.session_id_base64_url,
        input.dh_public_base64_url,
        pn.as_str(),
        n.as_str(),
        frank.as_str(),
    ];
    fields.join(AAD_SEPARATOR_V2)
}

/// Hybrid-signature preimage (§6.4/§8): `domain + " | " + canonicalJson`.
#[must_use]
pub fn envelope_signature_preimage_v2(canonical_envelope: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(
        ENVELOPE_SIGNATURE_DOMAIN_V2.len() + AAD_SEPARATOR_V2.len() + canonical_envelope.len(),
    );
    preimage.extend_from_slice(ENVELOPE_SIGNATURE_DOMAIN_V2.as_bytes());
    preimage.extend_from_slice(AAD_SEPARATOR_V2.as_bytes());
    preimage.extend_from_slice(canonical_envelope);
    preimage
}
