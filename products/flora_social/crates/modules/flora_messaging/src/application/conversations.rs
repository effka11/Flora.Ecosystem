//! Сервис списка диалогов / unread — паритет `ConversationService` (C#).

use std::sync::Arc;

use flora_auth_contracts::AccountDirectory;
use flora_messaging_contracts::{
    ConversationListItemDto, DeleteConversationOutcome, DeleteMessageOutcome,
    LegacyConversationListItemDto, LegacyMessageThreadItemDto, LegacySendMessageRequest,
    LegacySendMessageResultDto, MessageConversationKind, MessageItemDto, MessageReadNotifier,
    MessageSentContext, MessageSentNotifier, MessageTypingNotifier, MessagesPageDto,
    PostConversationMessageRequest, PushPreviewTarget, PushPreviewTargetProvider,
    SendMessageResultDto,
};
use flora_shared::time_fmt::format_utc_millis;
use flora_shared::uuid_v5::dm_conversation_uuid;
use flora_users_contracts::{FeedAuthorProfiles, MessagesAccess, OnlineStatusAccess, UserPresence};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::cursor::{decode_cursor, encode_cursor};
use crate::application::franking::FrankingService;
#[cfg(not(feature = "fcs2"))]
use crate::application::franking::{TaggedIngest, build_insert_receipt, tagged_ingest_action};
use crate::infrastructure::MessagingRepo;

/// Элемент списка диалогов плюс аддитивный ключ `otherAccountBlocked`.
///
/// Санкция — данные Users, а `ConversationListItemDto` заморожен в contracts-крейте,
/// поэтому флаг досыпается здесь, во владельце HTTP-поверхности Messaging.
/// Источник — `FeedAuthorProfiles` (в снимке профиля уже есть `account_blocked`),
/// так что дополнительного запроса к Users не появляется.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationListItemWithBlockDto {
    #[serde(flatten)]
    pub item: ConversationListItemDto,
    pub other_account_blocked: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationsPageWithBlocksDto {
    pub items: Vec<ConversationListItemWithBlockDto>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Ошибки POST message (маппятся в HTTP в `http/mod.rs`).
#[derive(Debug, Clone)]
pub enum SendMessageError {
    BadRequest(String),
    NotFound(String),
    Forbidden(String),
    SigningUnavailable,
    /// FCS-2 отказ с точным §16-кодом и HTTP-статусом.
    Rejected {
        status: u16,
        code: &'static str,
        error: String,
    },
    /// Ошибка хранилища/внутренняя инварианта (500).
    Internal(String),
    /// FCS-2 §11 media ещё не подключён: v1-only asset arrays на v2 wire — fail-closed.
    V2MediaNotSupported,
}

/// §16 rejection of a non-`fscp2:` wire in the `fcs2` profile (`FCS2-5a`).
///
/// The default profile never calls it: v1/unknown wires keep the v1 path until
/// `FCS2-7a`. The code mirrors `FscpV2ErrorCode::WireUnsupportedSuite`.
#[cfg(feature = "fcs2")]
fn unsupported_v2_suite() -> SendMessageError {
    SendMessageError::Rejected {
        status: 400,
        code: "messaging.e2e.wire.unsupported_suite",
        error: "The FCS-2 send path accepts only fscp2: wire.".into(),
    }
}

/// Maximum number of attachment asset uuids per kind on one message. It bounds
/// the per-message asset lookups and the link table rows before any DB work.
pub const MAX_MESSAGE_ASSET_UUIDS: usize = 20;

/// Rejects oversized attachment lists before the send path touches any port.
fn validate_asset_counts(
    voice: &[Uuid],
    image: &[Uuid],
    video: &[Uuid],
) -> Result<(), SendMessageError> {
    if voice.len() > MAX_MESSAGE_ASSET_UUIDS
        || image.len() > MAX_MESSAGE_ASSET_UUIDS
        || video.len() > MAX_MESSAGE_ASSET_UUIDS
    {
        return Err(SendMessageError::BadRequest(format!(
            "Слишком много вложений в сообщении: допустимо не более {MAX_MESSAGE_ASSET_UUIDS} каждого типа."
        )));
    }
    Ok(())
}

pub struct ConversationService {
    repo: Arc<MessagingRepo>,
    accounts: Arc<dyn AccountDirectory>,
    profiles: Arc<dyn FeedAuthorProfiles>,
    presence: Arc<dyn UserPresence>,
    online_access: Arc<dyn OnlineStatusAccess>,
    messages_access: Arc<dyn MessagesAccess>,
    sent_notifier: Arc<dyn MessageSentNotifier>,
    typing_notifier: Arc<dyn MessageTypingNotifier>,
    read_notifier: Arc<dyn MessageReadNotifier>,
    preview_targets: Arc<dyn PushPreviewTargetProvider>,
    franking: Arc<FrankingService>,
    /// FCS-2 send path (`fcs2` profile only); `None` — wiring не выполнен.
    #[cfg(feature = "fcs2")]
    fscp_v2: Option<Arc<crate::application::fscp_v2::FscpV2SendService>>,
    /// Источник времени для v2 send; тесты подменяют его на фиксированный.
    #[cfg(feature = "fcs2")]
    fscp_v2_clock: fn() -> OffsetDateTime,
}

impl ConversationService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        repo: Arc<MessagingRepo>,
        accounts: Arc<dyn AccountDirectory>,
        profiles: Arc<dyn FeedAuthorProfiles>,
        presence: Arc<dyn UserPresence>,
        online_access: Arc<dyn OnlineStatusAccess>,
        messages_access: Arc<dyn MessagesAccess>,
        sent_notifier: Arc<dyn MessageSentNotifier>,
        typing_notifier: Arc<dyn MessageTypingNotifier>,
        read_notifier: Arc<dyn MessageReadNotifier>,
        preview_targets: Arc<dyn PushPreviewTargetProvider>,
        franking: Arc<FrankingService>,
    ) -> Self {
        Self {
            repo,
            accounts,
            profiles,
            presence,
            online_access,
            messages_access,
            sent_notifier,
            typing_notifier,
            read_notifier,
            preview_targets,
            franking,
            #[cfg(feature = "fcs2")]
            fscp_v2: None,
            #[cfg(feature = "fcs2")]
            fscp_v2_clock: OffsetDateTime::now_utc,
        }
    }

    /// Подключить FCS-2 send path (`fcs2` профиль). Без вызова v2 wire остаётся
    /// нераспознанным и попадает в v1-ошибку — fail-closed, как и раньше.
    #[cfg(feature = "fcs2")]
    #[must_use]
    pub fn with_fscp_v2(
        mut self,
        service: Arc<crate::application::fscp_v2::FscpV2SendService>,
    ) -> Self {
        self.fscp_v2 = Some(service);
        self
    }

    /// Подменить время v2 send (тесты; прод — `OffsetDateTime::now_utc`).
    #[cfg(feature = "fcs2")]
    #[must_use]
    pub fn with_fscp_v2_clock(mut self, clock: fn() -> OffsetDateTime) -> Self {
        self.fscp_v2_clock = clock;
        self
    }

    pub async fn push_preview_targets(
        &self,
        sender_uuid: Uuid,
        recipient_uuid: Uuid,
    ) -> Result<Vec<PushPreviewTarget>, SendMessageError> {
        if sender_uuid == recipient_uuid {
            return Ok(Vec::new());
        }
        let can_send = self
            .messages_access
            .can_send_messages(sender_uuid, recipient_uuid)
            .await
            .map_err(SendMessageError::BadRequest)?;
        if !can_send {
            return Err(SendMessageError::Forbidden(
                "Пользователь ограничил входящие сообщения.".into(),
            ));
        }
        self.preview_targets
            .targets_for(recipient_uuid)
            .await
            .map_err(SendMessageError::BadRequest)
    }

    pub async fn total_unread_count(&self, user_uuid: Uuid) -> Result<i64, String> {
        self.repo.total_unread_count(user_uuid).await
    }

    pub async fn conversations_page(
        &self,
        user_uuid: Uuid,
        cursor: Option<&str>,
        take: i32,
    ) -> Result<ConversationsPageWithBlocksDto, String> {
        let take = take.clamp(1, 100) as usize;
        let cursor_at = decode_cursor(cursor);

        let peers = self.repo.peer_rows(user_uuid).await?;
        let filtered: Vec<_> = match cursor_at {
            Some(at) => peers
                .into_iter()
                .filter(|p| p.last_message_at < at)
                .collect(),
            None => peers,
        };

        let has_more = filtered.len() > take;
        let page: Vec<_> = filtered.into_iter().take(take).collect();

        if page.is_empty() {
            return Ok(ConversationsPageWithBlocksDto {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            });
        }

        let other_uuids: Vec<Uuid> = page.iter().map(|p| p.other_user_uuid).collect();
        let (usernames, profiles, last_seen, online_flags, can_see_by) = tokio::join!(
            self.accounts.usernames_by_uuids(&other_uuids),
            self.profiles.by_uuids(&other_uuids),
            self.presence.last_seen_by_uuids(&other_uuids),
            self.presence.is_online_by_uuids(&other_uuids),
            self.online_access
                .can_see_online_many(user_uuid, &other_uuids),
        );
        let usernames = usernames?;
        let profiles = profiles?;
        let last_seen = last_seen?;
        let online_flags = online_flags?;
        let can_see_by = can_see_by?;

        let user_by: std::collections::HashMap<_, _> = usernames.into_iter().collect();
        let prof_by: std::collections::HashMap<_, _> =
            profiles.into_iter().map(|p| (p.user_uuid, p)).collect();
        let seen_by: std::collections::HashMap<_, _> = last_seen.into_iter().collect();
        let online_by: std::collections::HashMap<_, _> = online_flags.into_iter().collect();

        let mut items = Vec::with_capacity(page.len());
        for peer in &page {
            let username = user_by
                .get(&peer.other_user_uuid)
                .cloned()
                .unwrap_or_default();
            let prof = prof_by.get(&peer.other_user_uuid);
            let display = prof
                .map(|p| p.display_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| username.clone());
            let avatar = prof.and_then(|p| p.avatar_uuid.map(|u| u.to_string()));

            let can_see = can_see_by
                .get(&peer.other_user_uuid)
                .copied()
                .unwrap_or(false);
            let (other_user_is_online, other_user_last_seen_at) = resolve_online_for_viewer(
                can_see,
                *online_by.get(&peer.other_user_uuid).unwrap_or(&false),
                seen_by.get(&peer.other_user_uuid).copied(),
            );

            items.push(ConversationListItemWithBlockDto {
                item: ConversationListItemDto {
                    conversation_uuid: dm_conversation_uuid(&user_uuid, &peer.other_user_uuid),
                    other_user_uuid: peer.other_user_uuid,
                    other_username: username,
                    other_display_name: display,
                    other_avatar_uuid: avatar,
                    last_message_encrypted_for_me: peer.last_encrypted_for_me.clone(),
                    last_message_content: peer.last_content.clone(),
                    last_message_at: format_utc(peer.last_message_at),
                    last_message_is_from_me: peer.last_is_from_me,
                    last_message_is_read: peer.last_is_read,
                    unread_count: peer.unread_count,
                    other_user_is_online,
                    other_user_last_seen_at,
                },
                other_account_blocked: prof.is_some_and(|p| p.account_blocked),
            });
        }

        let next_cursor = if has_more {
            page.last().map(|p| encode_cursor(p.last_message_at))
        } else {
            None
        };

        Ok(ConversationsPageWithBlocksDto {
            items,
            next_cursor,
            has_more,
        })
    }

    /// Резолвит собеседника диалога без скана всех сообщений:
    /// известный `other_user_uuid` проверяется напрямую по `dm_conversation_uuid`,
    /// и только legacy-клиент без него уходит в лёгкий список peer-uuid.
    async fn resolve_other(
        &self,
        user_uuid: Uuid,
        conversation_uuid: Uuid,
        other_user_uuid: Option<Uuid>,
    ) -> Result<Option<Uuid>, String> {
        if let Some(other) = other_user_uuid
            .filter(|u| !u.is_nil() && *u != user_uuid)
            .filter(|other| dm_conversation_uuid(&user_uuid, other) == conversation_uuid)
        {
            return Ok(Some(other));
        }
        let partners = self.repo.peer_user_uuids(user_uuid).await?;
        Ok(resolve_other_user(
            user_uuid,
            partners,
            conversation_uuid,
            other_user_uuid,
        ))
    }

    pub async fn messages_page(
        &self,
        user_uuid: Uuid,
        conversation_uuid: Uuid,
        other_user_uuid: Option<Uuid>,
        cursor: Option<&str>,
        take: i32,
    ) -> Result<Option<MessagesPageDto>, String> {
        let take = take.clamp(1, 100) as usize;
        let cursor_at = decode_cursor(cursor);

        let Some(other_uuid) = self
            .resolve_other(user_uuid, conversation_uuid, other_user_uuid)
            .await?
        else {
            return Ok(None);
        };

        let rows = self
            .repo
            .messages_page(user_uuid, other_uuid, cursor_at, take + 1)
            .await?;

        let has_more = rows.len() > take;
        let page: Vec<_> = rows.into_iter().take(take).collect();

        let items: Vec<MessageItemDto> = page
            .iter()
            .map(|m| MessageItemDto {
                message_uuid: m.message_uuid,
                sender_user_uuid: m.sender_user_uuid,
                encrypted_for_me: m.encrypted_for_me.clone(),
                content: m.content.clone(),
                created_at: format_utc(m.created_at),
                is_read: m.is_read,
                is_from_me: m.is_from_me,
                voice_asset_uuids: m.voice_asset_uuids.clone(),
                image_asset_uuids: m.image_asset_uuids.clone(),
                video_asset_uuids: m.video_asset_uuids.clone(),
                server_frank_receipt: None,
                frank_tag_base64_url: None,
            })
            .collect();
        let mut items = items;
        let ids: Vec<Uuid> = items.iter().map(|m| m.message_uuid).collect();
        let receipts = self.franking.receipts_map(&ids).await?;
        for item in &mut items {
            if let Some((receipt, tag)) = receipts.get(&item.message_uuid) {
                item.server_frank_receipt = Some(receipt.clone());
                item.frank_tag_base64_url = Some(tag.clone());
            }
        }

        let next_cursor = if has_more {
            page.last().map(|m| encode_cursor(m.created_at))
        } else {
            None
        };

        Ok(Some(MessagesPageDto {
            items,
            next_cursor,
            has_more,
        }))
    }

    pub async fn send_message(
        &self,
        sender_uuid: Uuid,
        conversation_uuid: Uuid,
        request: PostConversationMessageRequest,
    ) -> Result<SendMessageResultDto, SendMessageError> {
        if request.encrypted_for_receiver.trim().is_empty()
            || request.encrypted_for_sender.trim().is_empty()
        {
            return Err(SendMessageError::BadRequest(
                "Поля encryptedForReceiver и encryptedForSender обязательны.".into(),
            ));
        }
        validate_asset_counts(
            &request.voice_asset_uuids,
            &request.image_asset_uuids,
            &request.video_asset_uuids,
        )?;

        // FCS-2: v2 wire обслуживается отдельным §7-проходом; v1 путь не меняется
        // в default-профиле. В `fcs2`-профиле v1/unknown suite отклоняется точным
        // §16-кодом: смешивать v1-конверты с v2-store нельзя (FCS2-5a).
        #[cfg(feature = "fcs2")]
        {
            if !request
                .encrypted_for_receiver
                .starts_with(fscp_core::v2::envelope::FSCP_V2_WIRE_PREFIX)
            {
                return Err(unsupported_v2_suite());
            }
            // §11 media v2 не подключён: v1-bindings на v2 wire молча терять нельзя.
            if !request.voice_asset_uuids.is_empty()
                || !request.image_asset_uuids.is_empty()
                || !request.video_asset_uuids.is_empty()
            {
                return Err(SendMessageError::V2MediaNotSupported);
            }
            return self
                .send_message_v2(sender_uuid, conversation_uuid, request)
                .await;
        }

        // The v1 send path is retained for the default profile; the `fcs2`
        // profile is v2-only and never reaches it (FCS2-5a, D15).
        #[cfg(not(feature = "fcs2"))]
        {
            let receiver_uuid =
                fscp_core::try_extract_receiver(&request.encrypted_for_receiver, sender_uuid)
                    .map_err(SendMessageError::BadRequest)?;

            let expected_conv = dm_conversation_uuid(&sender_uuid, &receiver_uuid);
            if expected_conv != conversation_uuid {
                return Err(SendMessageError::BadRequest(
                    "conversationUuid в пути не совпадает с участниками FSCP wire.".into(),
                ));
            }

            fscp_core::try_validate_dual_wire(
                &request.encrypted_for_receiver,
                &request.encrypted_for_sender,
                sender_uuid,
                receiver_uuid,
            )
            .map_err(SendMessageError::BadRequest)?;

            // Errata-5 (defense-in-depth): после замороженного валидатора формы —
            // криптопроверка Ed25519-подписи конверта. Содержимое по-прежнему
            // не расшифровывается (§4.4), отклоняется только порченый/подделанный конверт.
            fscp_core::verify_envelope_signature(&request.encrypted_for_receiver)
                .map_err(SendMessageError::BadRequest)?;
            let wire_message_uuid =
                fscp_core::extract_message_uuid(&request.encrypted_for_receiver)
                    .map_err(SendMessageError::BadRequest)?;
            let frank_tag = fscp_core::extract_frank_tag(&request.encrypted_for_receiver)
                .map_err(SendMessageError::BadRequest)?;
            if tagged_ingest_action(frank_tag.is_some(), self.franking.signer().is_some())
                == TaggedIngest::FailClosed
            {
                return Err(SendMessageError::SigningUnavailable);
            }

            // Device revocation policy (FSCP.md §Device revocation, golden
            // fscp-revoked-device-v1.json): wire от отозванного senderDeviceUuid
            // отклоняется. Bootstrap sentinel v1 не имеет bindings — без запроса к БД.
            let sender_device =
                fscp_core::extract_sender_device_uuid(&request.encrypted_for_receiver)
                    .map_err(SendMessageError::BadRequest)?;
            if sender_device != fscp_core::BOOTSTRAP_DEVICE_UUID
                && self
                    .repo
                    .is_sender_device_revoked(sender_uuid, sender_device)
                    .await
                    .map_err(SendMessageError::BadRequest)?
            {
                return Err(SendMessageError::Forbidden(
                    fscp_core::REVOKED_SENDER_DEVICE_ERROR.into(),
                ));
            }

            let receiver_exists = self
                .accounts
                .get_public(receiver_uuid)
                .await
                .map_err(SendMessageError::BadRequest)?;
            if receiver_exists.is_none() {
                return Err(SendMessageError::NotFound("Получатель не найден.".into()));
            }

            let can_send = self
                .messages_access
                .can_send_messages(sender_uuid, receiver_uuid)
                .await
                .map_err(SendMessageError::BadRequest)?;
            if !can_send {
                return Err(SendMessageError::Forbidden(
                    "Пользователь ограничил входящие сообщения.".into(),
                ));
            }

            // Push preview — advisory. Повреждённый/stale target не блокирует message;
            // Notifications повторно сверит installation+key с актуальным token.
            let mut encrypted_push_previews = Vec::new();
            let mut seen_preview_targets = std::collections::HashSet::new();
            for candidate in request.encrypted_push_previews.iter().take(8) {
                match fscp_core::try_validate_notification_preview(
                    &candidate.envelope,
                    &request.encrypted_for_receiver,
                    receiver_uuid,
                ) {
                    Ok(summary)
                        if summary.recipient_installation_uuid == candidate.installation_uuid
                            && summary.preview_key_id == candidate.preview_key_id
                            && summary.conversation_uuid == conversation_uuid
                            && summary.wire_message_uuid == wire_message_uuid
                            && summary.is_fresh_at(time::OffsetDateTime::now_utc())
                            && seen_preview_targets.insert((
                                candidate.installation_uuid,
                                candidate.preview_key_id,
                            )) =>
                    {
                        encrypted_push_previews.push(candidate.clone());
                    }
                    Ok(_) | Err(_) => {
                        tracing::warn!(
                            sender = %sender_uuid,
                            recipient = %receiver_uuid,
                            installation = %candidate.installation_uuid,
                            "dropped invalid encrypted push preview"
                        );
                    }
                }
            }

            let voice_uuids = dedupe_uuids(request.voice_asset_uuids);
            let image_uuids = dedupe_uuids(request.image_asset_uuids);
            let video_uuids = dedupe_uuids(request.video_asset_uuids);

            let frank_receipt = match (frank_tag, self.franking.signer()) {
                (Some(tag), Some(signer)) => Some(build_insert_receipt(
                    signer.as_ref(),
                    Uuid::nil(),
                    wire_message_uuid,
                    conversation_uuid,
                    sender_uuid,
                    receiver_uuid,
                    tag,
                    OffsetDateTime::now_utc(),
                )),
                _ => None,
            };

            let result = self
                .repo
                .send_message(
                    sender_uuid,
                    receiver_uuid,
                    &request.encrypted_for_receiver,
                    &request.encrypted_for_sender,
                    &voice_uuids,
                    &image_uuids,
                    &video_uuids,
                    frank_receipt.as_ref(),
                )
                .await
                .map_err(SendMessageError::BadRequest)?;

            self.sent_notifier
                .notify(MessageSentContext {
                    conversation_uuid,
                    recipient_user_uuid: receiver_uuid,
                    sender_user_uuid: sender_uuid,
                    persisted_message_uuid: result.message_uuid,
                    wire_message_uuid,
                    encrypted_push_previews,
                    skip_push: false,
                    kind: MessageConversationKind::Dm,
                })
                .await;

            Ok(SendMessageResultDto {
                message_uuid: result.message_uuid,
                created_at: format_utc(result.created_at),
                encrypted_for_me: result.encrypted_for_sender,
            })
        }
    }

    /// FCS-2 §7 send; `conversation_uuid` и `sender_uuid` — путь/аутентификация.
    #[cfg(feature = "fcs2")]
    async fn send_message_v2(
        &self,
        sender_uuid: Uuid,
        conversation_uuid: Uuid,
        request: PostConversationMessageRequest,
    ) -> Result<SendMessageResultDto, SendMessageError> {
        let Some(service) = self.fscp_v2.as_ref() else {
            return Err(SendMessageError::Internal(
                "FCS-2 send path не сконфигурирован".into(),
            ));
        };
        let accepted = service
            .send(
                sender_uuid,
                conversation_uuid,
                &request.encrypted_for_receiver,
                &request.encrypted_for_sender,
                (self.fscp_v2_clock)(),
            )
            .await
            .map_err(v2_send_error)?;

        // Exact replay — stored result без повторного push (D37).
        if !accepted.replayed {
            self.sent_notifier
                .notify(MessageSentContext {
                    conversation_uuid,
                    recipient_user_uuid: accepted.receiver_user_uuid,
                    sender_user_uuid: sender_uuid,
                    persisted_message_uuid: accepted.message_uuid,
                    wire_message_uuid: accepted.wire_message_uuid,
                    // v2 preview (§14) — отдельный substep; v1-preview валидатор
                    // к v2 wire не применяется.
                    encrypted_push_previews: Vec::new(),
                    skip_push: false,
                    kind: MessageConversationKind::Dm,
                })
                .await;
        }

        Ok(SendMessageResultDto {
            message_uuid: accepted.message_uuid,
            created_at: format_utc(accepted.created_at),
            encrypted_for_me: accepted.encrypted_for_sender,
        })
    }

    pub async fn mark_read(
        &self,
        user_uuid: Uuid,
        conversation_uuid: Uuid,
        other_user_uuid: Option<Uuid>,
    ) -> Result<bool, String> {
        let Some(other_uuid) = self
            .resolve_other(user_uuid, conversation_uuid, other_user_uuid)
            .await?
        else {
            return Ok(false);
        };
        let rows = self.repo.mark_read(user_uuid, other_uuid).await?;
        if rows > 0 {
            self.read_notifier
                .notify_read(other_uuid, conversation_uuid, user_uuid)
                .await;
        }
        Ok(true)
    }

    pub async fn set_typing(
        &self,
        user_uuid: Uuid,
        conversation_uuid: Uuid,
        other_user_uuid: Option<Uuid>,
        is_typing: bool,
    ) -> Result<bool, String> {
        let Some(other_uuid) = self
            .resolve_other(user_uuid, conversation_uuid, other_user_uuid)
            .await?
        else {
            return Ok(false);
        };
        // Typing follows the same incoming-messages gate as `send_message`;
        // denied pairs return `Ok(false)` (HTTP 404) so a block is not revealed.
        if !self
            .messages_access
            .can_send_messages(user_uuid, other_uuid)
            .await?
        {
            return Ok(false);
        }
        self.typing_notifier
            .notify_typing(other_uuid, conversation_uuid, user_uuid, is_typing)
            .await;
        Ok(true)
    }

    pub async fn delete_message(
        &self,
        user_uuid: Uuid,
        conversation_uuid: Uuid,
        message_uuid: Uuid,
    ) -> Result<DeleteMessageOutcome, String> {
        self.repo
            .delete_message(user_uuid, conversation_uuid, message_uuid)
            .await
    }

    pub async fn delete_conversation(
        &self,
        user_uuid: Uuid,
        conversation_uuid: Uuid,
        other_user_uuid: Option<Uuid>,
    ) -> Result<DeleteConversationOutcome, String> {
        let Some(other_uuid) = self
            .resolve_other(user_uuid, conversation_uuid, other_user_uuid)
            .await?
        else {
            return Ok(DeleteConversationOutcome::NotFound);
        };
        self.repo.delete_conversation(user_uuid, other_uuid).await
    }

    /// `GET /api/auth/conversations` — полный список (без cursor), C# shape.
    pub async fn legacy_conversations(
        &self,
        user_uuid: Uuid,
    ) -> Result<Vec<LegacyConversationListItemDto>, String> {
        let peers = self.repo.peer_rows(user_uuid).await?;
        if peers.is_empty() {
            return Ok(Vec::new());
        }

        let other_uuids: Vec<Uuid> = peers.iter().map(|p| p.other_user_uuid).collect();
        let (usernames, profiles, last_seen, online_flags, can_see_by) = tokio::join!(
            self.accounts.usernames_by_uuids(&other_uuids),
            self.profiles.by_uuids(&other_uuids),
            self.presence.last_seen_by_uuids(&other_uuids),
            self.presence.is_online_by_uuids(&other_uuids),
            self.online_access
                .can_see_online_many(user_uuid, &other_uuids),
        );
        let usernames = usernames?;
        let profiles = profiles?;
        let last_seen = last_seen?;
        let online_flags = online_flags?;
        let can_see_by = can_see_by?;

        let user_by: std::collections::HashMap<_, _> = usernames.into_iter().collect();
        let prof_by: std::collections::HashMap<_, _> =
            profiles.into_iter().map(|p| (p.user_uuid, p)).collect();
        let seen_by: std::collections::HashMap<_, _> = last_seen.into_iter().collect();
        let online_by: std::collections::HashMap<_, _> = online_flags.into_iter().collect();

        let mut items = Vec::with_capacity(peers.len());
        for peer in &peers {
            let username = user_by
                .get(&peer.other_user_uuid)
                .cloned()
                .unwrap_or_default();
            let prof = prof_by.get(&peer.other_user_uuid);
            let display = prof
                .map(|p| p.display_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| username.clone());
            let avatar = prof.and_then(|p| p.avatar_uuid.map(|u| u.to_string()));

            let can_see = can_see_by
                .get(&peer.other_user_uuid)
                .copied()
                .unwrap_or(false);
            let (other_user_is_online, other_user_last_seen_at) = resolve_online_for_viewer(
                can_see,
                *online_by.get(&peer.other_user_uuid).unwrap_or(&false),
                seen_by.get(&peer.other_user_uuid).copied(),
            );

            items.push(LegacyConversationListItemDto {
                other_user_uuid: peer.other_user_uuid,
                other_username: username,
                other_display_name: display,
                other_avatar_uuid: avatar,
                other_user_e2e_public_key_base64: None,
                last_message_uuid: peer.last_message_uuid,
                last_message_content: truncate_preview(peer.last_content.as_deref()),
                last_message_encrypted_for_me: peer.last_encrypted_for_me.clone(),
                last_message_is_from_me: peer.last_is_from_me,
                last_message_at: format_utc(peer.last_message_at),
                unread_count: peer.unread_count,
                other_user_is_online,
                other_user_last_seen_at,
            });
        }

        Ok(items)
    }

    /// `GET /api/auth/conversations/with/{other}` — skip/take, C# shape.
    pub async fn legacy_messages_with(
        &self,
        user_uuid: Uuid,
        other_user_uuid: Uuid,
        skip: i32,
        take: i32,
    ) -> Result<Result<Vec<LegacyMessageThreadItemDto>, SendMessageError>, String> {
        if other_user_uuid == user_uuid {
            return Ok(Err(SendMessageError::BadRequest(
                "Нельзя запросить переписку с самим собой.".into(),
            )));
        }
        let skip = flora_shared::list_window::bounded_skip(skip) as usize;
        let take = take.clamp(1, 100) as usize;
        let rows = self
            .repo
            .messages_offset_page(user_uuid, other_user_uuid, skip, take)
            .await?;
        let mut items: Vec<LegacyMessageThreadItemDto> = rows
            .into_iter()
            .map(|m| {
                let receiver_user_uuid = if m.is_from_me {
                    other_user_uuid
                } else {
                    user_uuid
                };
                LegacyMessageThreadItemDto {
                    message_uuid: m.message_uuid,
                    sender_user_uuid: m.sender_user_uuid,
                    receiver_user_uuid,
                    content: m.content,
                    encrypted_for_me: m.encrypted_for_me,
                    created_at: format_utc(m.created_at),
                    is_read: m.is_read,
                    is_from_me: m.is_from_me,
                    server_frank_receipt: None,
                    frank_tag_base64_url: None,
                }
            })
            .collect();
        let ids: Vec<Uuid> = items.iter().map(|m| m.message_uuid).collect();
        let receipts = self.franking.receipts_map(&ids).await?;
        for item in &mut items {
            if let Some((receipt, tag)) = receipts.get(&item.message_uuid) {
                item.server_frank_receipt = Some(receipt.clone());
                item.frank_tag_base64_url = Some(tag.clone());
            }
        }
        Ok(Ok(items))
    }

    /// `POST /api/auth/messages` — peer-based send, C# error texts + response shape.
    pub async fn legacy_send_message(
        &self,
        sender_uuid: Uuid,
        request: LegacySendMessageRequest,
    ) -> Result<LegacySendMessageResultDto, SendMessageError> {
        let to_uuid = request.to_user_uuid;
        if to_uuid == sender_uuid {
            return Err(SendMessageError::BadRequest(
                "Нельзя отправить сообщение себе.".into(),
            ));
        }

        let use_e2e = !request
            .encrypted_for_receiver
            .as_deref()
            .unwrap_or("")
            .is_empty()
            && !request
                .encrypted_for_sender
                .as_deref()
                .unwrap_or("")
                .is_empty();
        if !use_e2e {
            return Err(SendMessageError::BadRequest(
                "Сообщения принимаются только с end-to-end шифрованием (поля encryptedForReceiver и encryptedForSender). Обновите клиент."
                    .into(),
            ));
        }

        let encrypted_for_receiver = request
            .encrypted_for_receiver
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        let encrypted_for_sender = request
            .encrypted_for_sender
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        if encrypted_for_receiver.is_empty() || encrypted_for_sender.is_empty() {
            return Err(SendMessageError::BadRequest(
                "Для E2E нужны оба поля: encryptedForReceiver и encryptedForSender.".into(),
            ));
        }

        let conversation_uuid = dm_conversation_uuid(&sender_uuid, &to_uuid);
        let modern = PostConversationMessageRequest {
            encrypted_for_receiver,
            encrypted_for_sender,
            voice_asset_uuids: request.voice_asset_uuids,
            image_asset_uuids: request.image_asset_uuids,
            video_asset_uuids: Vec::new(),
            encrypted_push_previews: Vec::new(),
            push_preview: None,
        };

        match self
            .send_message(sender_uuid, conversation_uuid, modern)
            .await
        {
            Ok(r) => Ok(LegacySendMessageResultDto {
                message_uuid: r.message_uuid,
                content: None,
                encrypted_for_me: r.encrypted_for_me,
                created_at: r.created_at,
            }),
            Err(SendMessageError::NotFound(_)) => {
                Err(SendMessageError::NotFound("Пользователь не найден.".into()))
            }
            Err(e) => Err(e),
        }
    }

    /// `PATCH /api/auth/conversations/with/{other}/read` — всегда NoContent (как C#).
    pub async fn legacy_mark_read(
        &self,
        user_uuid: Uuid,
        other_user_uuid: Uuid,
    ) -> Result<(), String> {
        let rows = self.repo.mark_read(user_uuid, other_user_uuid).await?;
        if rows > 0 {
            let conversation_uuid = dm_conversation_uuid(&user_uuid, &other_user_uuid);
            self.read_notifier
                .notify_read(other_user_uuid, conversation_uuid, user_uuid)
                .await;
        }
        Ok(())
    }

    /// `DELETE /api/auth/conversations/with/{other}`.
    pub async fn legacy_delete_conversation(
        &self,
        user_uuid: Uuid,
        other_user_uuid: Uuid,
    ) -> Result<Result<DeleteConversationOutcome, SendMessageError>, String> {
        if other_user_uuid == user_uuid {
            return Ok(Err(SendMessageError::BadRequest(
                "Нельзя удалить диалог с самим собой.".into(),
            )));
        }
        Ok(Ok(self
            .repo
            .delete_conversation(user_uuid, other_user_uuid)
            .await?))
    }

    /// `DELETE /api/auth/messages/{messageUuid}` — без conversationUuid в пути.
    pub async fn legacy_delete_message(
        &self,
        user_uuid: Uuid,
        message_uuid: Uuid,
    ) -> Result<DeleteMessageOutcome, String> {
        self.repo
            .delete_message_by_uuid(user_uuid, message_uuid)
            .await
    }
}

fn truncate_preview(content: Option<&str>) -> Option<String> {
    let content = content?;
    let mut chars = content.chars();
    let prefix: String = chars.by_ref().take(80).collect();
    if chars.next().is_some() {
        Some(format!("{prefix}…"))
    } else {
        Some(prefix)
    }
}

#[cfg(not(feature = "fcs2"))]
fn dedupe_uuids(uuids: Vec<Uuid>) -> Vec<Uuid> {
    let mut seen = std::collections::HashSet::with_capacity(uuids.len());
    let mut out = Vec::with_capacity(uuids.len());
    for u in uuids {
        if u.is_nil() {
            continue;
        }
        if seen.insert(u) {
            out.push(u);
        }
    }
    out
}

fn resolve_other_user(
    user_uuid: Uuid,
    known_partners: impl IntoIterator<Item = Uuid>,
    conversation_uuid: Uuid,
    other_user_uuid: Option<Uuid>,
) -> Option<Uuid> {
    for partner in known_partners {
        if dm_conversation_uuid(&user_uuid, &partner) == conversation_uuid {
            return Some(partner);
        }
    }
    let other = other_user_uuid.filter(|u| !u.is_nil() && *u != user_uuid)?;
    if dm_conversation_uuid(&user_uuid, &other) == conversation_uuid {
        Some(other)
    } else {
        None
    }
}

fn format_utc(dt: OffsetDateTime) -> String {
    format_utc_millis(dt).unwrap_or_default()
}

#[cfg(feature = "fcs2")]
fn v2_send_error(reject: crate::application::fscp_v2::FscpV2SendReject) -> SendMessageError {
    use crate::application::fscp_v2::FscpV2SendReject;
    match reject {
        FscpV2SendReject::Wire(code) => SendMessageError::Rejected {
            status: code.http_status(),
            code: code.as_str(),
            error: code.as_str().to_string(),
        },
        FscpV2SendReject::RecipientForbidden => {
            SendMessageError::Forbidden("Получатель ограничил входящие сообщения.".into())
        }
        FscpV2SendReject::UntrustedDeviceForbidden => SendMessageError::Forbidden(
            "Устройство не доверено: отправка сообщений недоступна.".into(),
        ),
        FscpV2SendReject::SigningUnavailable => SendMessageError::SigningUnavailable,
        FscpV2SendReject::Internal(error) => SendMessageError::Internal(error),
    }
}

/// Resolve online for viewer using Users hot-path flag + last_seen for text.
fn resolve_online_for_viewer(
    can_see: bool,
    is_online: bool,
    last_seen: Option<OffsetDateTime>,
) -> (bool, Option<String>) {
    if !can_see {
        return (false, None);
    }
    let last_seen_at = last_seen.map(format_utc);
    (is_online, last_seen_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(other_account_blocked: bool) -> ConversationListItemWithBlockDto {
        ConversationListItemWithBlockDto {
            item: ConversationListItemDto {
                conversation_uuid: Uuid::from_u128(1),
                other_user_uuid: Uuid::from_u128(2),
                other_username: "bob".into(),
                other_display_name: "Bob".into(),
                other_avatar_uuid: None,
                last_message_encrypted_for_me: None,
                last_message_content: None,
                last_message_at: "2026-08-18T12:00:00.000Z".into(),
                last_message_is_from_me: false,
                last_message_is_read: false,
                unread_count: 0,
                other_user_is_online: false,
                other_user_last_seen_at: None,
            },
            other_account_blocked,
        }
    }

    /// Ключ `otherAccountBlocked` заморожен: его читает `@flora/client-core`.
    #[test]
    fn conversation_peer_carries_flat_other_account_blocked() {
        let json = serde_json::to_value(item(true)).expect("json");
        assert_eq!(json["otherAccountBlocked"], serde_json::json!(true));
        assert_eq!(json["otherUsername"], serde_json::json!("bob"));
        assert!(json["otherAvatarUuid"].is_null());
        assert_eq!(json["lastMessageIsRead"], serde_json::json!(false));

        let json = serde_json::to_value(item(false)).expect("json");
        assert_eq!(json["otherAccountBlocked"], serde_json::json!(false));
    }

    #[test]
    fn conversations_page_keeps_cursor_keys() {
        let json = serde_json::to_value(ConversationsPageWithBlocksDto {
            items: vec![item(false)],
            next_cursor: None,
            has_more: false,
        })
        .expect("json");
        assert!(json["items"].is_array());
        assert!(json["nextCursor"].is_null());
        assert_eq!(json["hasMore"], serde_json::json!(false));
    }

    /// FCS2-5a: the `fcs2` profile accepts only `fscp2:` wire; the exact §16 code
    /// reaches the HTTP mapping. The default profile never calls this helper.
    #[cfg(feature = "fcs2")]
    #[test]
    fn fcs2_profile_rejects_a_non_v2_wire_with_the_exact_code() {
        let reject = unsupported_v2_suite();
        match reject {
            SendMessageError::Rejected {
                status,
                code,
                error,
            } => {
                assert_eq!(status, 400);
                assert_eq!(code, "messaging.e2e.wire.unsupported_suite");
                assert!(!error.is_empty());
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[derive(Default)]
    struct RecordingTypingNotifier {
        calls: std::sync::Mutex<Vec<(Uuid, Uuid, Uuid, bool)>>,
    }

    impl MessageTypingNotifier for RecordingTypingNotifier {
        fn notify_typing(
            &self,
            recipient_user_uuid: Uuid,
            conversation_uuid: Uuid,
            sender_user_uuid: Uuid,
            is_typing: bool,
        ) -> flora_messaging_contracts::BoxFuture<'_, ()> {
            self.calls.lock().expect("typing calls").push((
                recipient_user_uuid,
                conversation_uuid,
                sender_user_uuid,
                is_typing,
            ));
            Box::pin(async {})
        }
    }

    fn typing_service(
        allow_messages: bool,
        notifier: Arc<RecordingTypingNotifier>,
    ) -> ConversationService {
        use crate::application::franking::FrankingService;
        use crate::application::test_ports::{
            RecordingSanctions, StubAccounts, StubOnlineStatus, StubPresence, StubProfiles,
            lazy_pool,
        };
        use crate::infrastructure::FrankingRepo;

        let accounts: Arc<dyn AccountDirectory> = Arc::new(StubAccounts);
        let franking = Arc::new(FrankingService::new(
            Arc::new(FrankingRepo::new(lazy_pool())),
            None,
            accounts.clone(),
            Arc::new(RecordingSanctions::default()),
        ));
        ConversationService::new(
            Arc::new(MessagingRepo::new(lazy_pool())),
            accounts,
            Arc::new(StubProfiles),
            Arc::new(StubPresence),
            Arc::new(StubOnlineStatus),
            Arc::new(crate::application::test_ports::StubMessagesAccess(
                allow_messages,
            )),
            Arc::new(flora_messaging_contracts::NoopMessageSentNotifier),
            notifier,
            Arc::new(flora_messaging_contracts::NoopMessageReadNotifier),
            Arc::new(flora_messaging_contracts::NoopPushPreviewTargetProvider),
            franking,
        )
    }

    #[tokio::test]
    async fn typing_is_dropped_without_notifying_when_messages_access_forbids() {
        let notifier = Arc::new(RecordingTypingNotifier::default());
        let service = typing_service(false, notifier.clone());
        let user = Uuid::from_u128(11);
        let other = Uuid::from_u128(12);
        let conversation = dm_conversation_uuid(&user, &other);

        let result = service
            .set_typing(user, conversation, Some(other), true)
            .await;

        assert_eq!(result, Ok(false));
        assert!(notifier.calls.lock().expect("typing calls").is_empty());
    }

    #[tokio::test]
    async fn typing_is_notified_when_messages_access_allows() {
        let notifier = Arc::new(RecordingTypingNotifier::default());
        let service = typing_service(true, notifier.clone());
        let user = Uuid::from_u128(21);
        let other = Uuid::from_u128(22);
        let conversation = dm_conversation_uuid(&user, &other);

        let result = service
            .set_typing(user, conversation, Some(other), true)
            .await;

        assert_eq!(result, Ok(true));
        assert_eq!(
            notifier.calls.lock().expect("typing calls").as_slice(),
            &[(other, conversation, user, true)]
        );
    }

    #[tokio::test]
    async fn oversized_attachment_lists_are_rejected_before_any_port_or_db_call() {
        let notifier = Arc::new(RecordingTypingNotifier::default());
        let service = typing_service(true, notifier);
        let sender = Uuid::from_u128(31);
        let receiver = Uuid::from_u128(32);
        let too_many: Vec<Uuid> = (0..=MAX_MESSAGE_ASSET_UUIDS as u128)
            .map(Uuid::from_u128)
            .collect();
        for (voice, image, video) in [
            (too_many.clone(), Vec::new(), Vec::new()),
            (Vec::new(), too_many.clone(), Vec::new()),
            (Vec::new(), Vec::new(), too_many.clone()),
        ] {
            let request = PostConversationMessageRequest {
                encrypted_for_receiver: "wire-for-receiver".into(),
                encrypted_for_sender: "wire-for-sender".into(),
                voice_asset_uuids: voice,
                image_asset_uuids: image,
                video_asset_uuids: video,
                encrypted_push_previews: Vec::new(),
                push_preview: None,
            };
            let result = service
                .send_message(sender, dm_conversation_uuid(&sender, &receiver), request)
                .await;
            assert!(
                matches!(result, Err(SendMessageError::BadRequest(_))),
                "oversized asset list must be rejected: {result:?}"
            );
        }

        let boundary: Vec<Uuid> = (0..MAX_MESSAGE_ASSET_UUIDS as u128)
            .map(Uuid::from_u128)
            .collect();
        assert!(validate_asset_counts(&boundary, &boundary, &boundary).is_ok());
    }

    #[cfg(not(feature = "fcs2"))]
    #[test]
    fn dedupe_uuids_keeps_order_and_drops_nil() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        assert_eq!(dedupe_uuids(vec![a, Uuid::nil(), b, a]), vec![a, b]);
    }
}
