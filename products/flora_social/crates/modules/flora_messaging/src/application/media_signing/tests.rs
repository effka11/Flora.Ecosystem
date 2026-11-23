//! Unit tests for the messaging media signer; no database — the seam is a stub.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use flora_shared::media_signing::InMemoryMediaSigningKeyRing;
use flora_users_contracts::BoxFuture;
use media_signing_contracts::url::MediaUrl;
use media_signing_contracts::{MediaOwnerModule, MediaSignRequest, MediaSignScope};

use super::*;
use crate::infrastructure::{MessagingAssetKind, MessagingAssetRow};

const NOW: i64 = 1_800_000_000;
const OWNER: Uuid = Uuid::from_u128(0xb11c_e001);
const VIEWER: Uuid = Uuid::from_u128(0xb11c_e002);
const STRANGER: Uuid = Uuid::from_u128(0xb11c_e003);
const MESSAGE: Uuid = Uuid::from_u128(0xb11c_e004);
const GROUP: Uuid = Uuid::from_u128(0xb11c_e005);

fn uuid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn media_id(uuid: Uuid) -> String {
    format!("msg_{}", uuid.hyphenated())
}

fn host() -> MediaSigningHost {
    MediaSigningHost::new(
        Arc::new(InMemoryMediaSigningKeyRing::from_seed(
            "messaging:test-1",
            [9_u8; 32],
        )),
        "https://media.flora-s.net",
    )
}

fn row(kind: &str, uuid: Uuid) -> MessagingAssetRow {
    MessagingAssetRow {
        uuid,
        kind: kind.to_string(),
        owner_user_uuid: OWNER,
        receiver_user_uuid: Some(VIEWER),
        message_uuid: None,
        conversation_uuid: None,
    }
}

struct StubRepo {
    rows: Vec<MessagingAssetRow>,
    participant_messages: Vec<Uuid>,
    active_groups: Vec<Uuid>,
    bytes: HashMap<Uuid, Vec<u8>>,
    kind_calls: AtomicUsize,
    participant_calls: AtomicUsize,
    group_calls: AtomicUsize,
}

impl StubRepo {
    fn new(rows: Vec<MessagingAssetRow>) -> Self {
        Self {
            rows,
            participant_messages: Vec::new(),
            active_groups: Vec::new(),
            bytes: HashMap::new(),
            kind_calls: AtomicUsize::new(0),
            participant_calls: AtomicUsize::new(0),
            group_calls: AtomicUsize::new(0),
        }
    }
}

impl MessagingMediaSigningRepository for StubRepo {
    fn asset_kinds(
        &self,
        asset_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<MessagingAssetRow>, String>> {
        self.kind_calls.fetch_add(1, Ordering::SeqCst);
        let rows = self
            .rows
            .iter()
            .filter(|row| asset_uuids.contains(&row.uuid))
            .cloned()
            .collect();
        Box::pin(async move { Ok(rows) })
    }

    fn participant_message_ids(
        &self,
        message_uuids: &[Uuid],
        _user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
        self.participant_calls.fetch_add(1, Ordering::SeqCst);
        let ids = message_uuids
            .iter()
            .copied()
            .filter(|message| self.participant_messages.contains(message))
            .collect();
        Box::pin(async move { Ok(ids) })
    }

    fn active_group_ids(
        &self,
        conversation_uuids: &[Uuid],
        _user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
        self.group_calls.fetch_add(1, Ordering::SeqCst);
        let ids = conversation_uuids
            .iter()
            .copied()
            .filter(|group| self.active_groups.contains(group))
            .collect();
        Box::pin(async move { Ok(ids) })
    }

    fn asset_bytes(
        &self,
        asset_uuid: Uuid,
        _kind: MessagingAssetKind,
    ) -> BoxFuture<'_, Result<Option<Vec<u8>>, String>> {
        let bytes = self.bytes.get(&asset_uuid).cloned();
        Box::pin(async move { Ok(bytes) })
    }
}

fn signer(repo: StubRepo) -> MessagingMediaSigning {
    MessagingMediaSigning::new(Arc::new(repo), host())
}

fn request(media_id: String, scope: MediaSignScope, ttl_seconds: u32) -> MediaSignRequest {
    MediaSignRequest {
        media_id,
        scope,
        ttl_seconds,
    }
}

#[tokio::test]
async fn peer_image_signs_user_scope_with_owner_uid_and_loads_ciphertext() {
    let image = uuid(1);
    let mut repo = StubRepo::new(vec![row("image", image)]);
    repo.bytes.insert(image, vec![7, 7, 7]);
    let signing = signer(repo);

    let response = signing
        .sign(
            Some(VIEWER),
            &request(media_id(image), MediaSignScope::User, 60),
            NOW,
        )
        .await
        .expect("sign");
    assert_eq!(response.owner_module, MediaOwnerModule::Messaging);
    assert!(response.kid.starts_with("messaging:"));
    let url = MediaUrl::parse(&response.url).expect("url");
    assert_eq!(url.claims().user_id(), OWNER.to_string());

    let byte = signing.load(&url, NOW).await.expect("load").expect("bytes");
    assert_eq!(byte.content_type, "application/octet-stream");
    assert_eq!(byte.data, vec![7, 7, 7]);
}

#[tokio::test]
async fn chat_media_cannot_be_signed_public_or_anonymously() {
    let image = uuid(2);
    let signing = signer(StubRepo::new(vec![row("image", image)]));
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::Public, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request(media_id(image), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 301),
                NOW
            )
            .await,
        Err(MediaSignError::InvalidRequest(
            "ttlSeconds exceeds the scope cap"
        ))
    );
}

#[tokio::test]
async fn message_participants_can_read_while_strangers_cannot() {
    let image = uuid(3);
    let mut asset = row("image", image);
    asset.receiver_user_uuid = Some(STRANGER);
    asset.message_uuid = Some(MESSAGE);

    let denied = signer(StubRepo::new(vec![asset.clone()]));
    assert_eq!(
        denied
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );

    let mut repo = StubRepo::new(vec![asset]);
    repo.participant_messages.push(MESSAGE);
    let allowed = signer(repo);
    assert!(
        allowed
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 60),
                NOW
            )
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn video_follows_sender_or_participant_policy() {
    let video = uuid(4);
    let mut asset = row("video", video);
    asset.receiver_user_uuid = Some(VIEWER);
    // A receiver who is not bound to a message cannot read video bytes (parity
    // with the existing video route); the sender can.
    let signing = signer(StubRepo::new(vec![asset]));
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request(media_id(video), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    assert!(
        signing
            .sign(
                Some(OWNER),
                &request(media_id(video), MediaSignScope::User, 60),
                NOW
            )
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn group_media_requires_active_membership() {
    let image = uuid(5);
    let mut asset = row("group_image", image);
    asset.receiver_user_uuid = None;
    asset.conversation_uuid = Some(GROUP);

    let denied = signer(StubRepo::new(vec![asset.clone()]));
    assert_eq!(
        denied
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );

    let mut repo = StubRepo::new(vec![asset]);
    repo.active_groups.push(GROUP);
    let allowed = signer(repo);
    assert!(
        allowed
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 60),
                NOW
            )
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn foreign_prefix_ambiguous_id_and_malformed_id_fail_closed() {
    let image = uuid(6);
    let signing = signer(StubRepo::new(vec![row("image", image)]));
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request(
                    format!("cnt_{}", image.hyphenated()),
                    MediaSignScope::User,
                    60
                ),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request("msg_not-a-uuid".into(), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::NotFound)
    );

    let ambiguous = signer(StubRepo::new(vec![
        row("image", image),
        row("group_image", image),
    ]));
    assert_eq!(
        ambiguous
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::NotFound)
    );
}

#[tokio::test]
async fn batch_is_positional_bounded_and_fails_whole_response() {
    let image = uuid(7);
    let voice = uuid(8);
    let group_voice = uuid(9);
    let mut group = row("group_voice", group_voice);
    group.receiver_user_uuid = None;
    group.conversation_uuid = Some(GROUP);

    let mut repo = StubRepo::new(vec![row("image", image), row("voice", voice), group]);
    repo.active_groups.push(GROUP);
    let signing = signer(repo);

    let requests = vec![
        request(media_id(group_voice), MediaSignScope::User, 60),
        request(media_id(image), MediaSignScope::User, 60),
        request(media_id(voice), MediaSignScope::User, 60),
    ];
    let response = signing
        .sign_batch(Some(VIEWER), &requests, NOW)
        .await
        .expect("batch");
    assert_eq!(response.items.len(), 3);
    for (item, request) in response.items.iter().zip(&requests) {
        let url = MediaUrl::parse(&item.url).expect("url");
        assert_eq!(url.claims().media_id(), request.media_id);
    }

    let mixed = vec![
        requests[0].clone(),
        request(
            format!("cnt_{}", uuid(10).hyphenated()),
            MediaSignScope::User,
            60,
        ),
    ];
    assert_eq!(
        signing.sign_batch(Some(VIEWER), &mixed, NOW).await,
        Err(MediaSignError::Forbidden)
    );
}

#[tokio::test]
async fn batch_queries_are_bounded() {
    let image = uuid(11);
    let voice = uuid(12);
    let mut group = row("group_image", uuid(13));
    group.receiver_user_uuid = None;
    group.conversation_uuid = Some(GROUP);

    let mut repo = StubRepo::new(vec![row("image", image), row("voice", voice), group]);
    repo.active_groups.push(GROUP);
    let repo = Arc::new(repo);
    let signing = MessagingMediaSigning::new(repo.clone(), host());
    let requests = vec![
        request(media_id(image), MediaSignScope::User, 60),
        request(media_id(voice), MediaSignScope::User, 60),
        request(media_id(uuid(13)), MediaSignScope::User, 60),
    ];
    signing
        .sign_batch(Some(VIEWER), &requests, NOW)
        .await
        .expect("batch");
    assert_eq!(repo.kind_calls.load(Ordering::SeqCst), 1);
    assert_eq!(repo.participant_calls.load(Ordering::SeqCst), 1);
    assert_eq!(repo.group_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn tampered_expired_and_wrong_kid_urls_are_forbidden() {
    let image = uuid(14);
    let signing = signer(StubRepo::new(vec![row("image", image)]));
    let response = signing
        .sign(
            Some(VIEWER),
            &request(media_id(image), MediaSignScope::User, 60),
            NOW,
        )
        .await
        .expect("sign");
    let url = MediaUrl::parse(&response.url).expect("url");

    assert_eq!(
        signing.load(&url, NOW + 60 + 60).await,
        Err(MediaSignError::Forbidden)
    );
    let tampered = MediaUrl::parse(&response.url.replacen("sig=", "sig=A", 1)).expect("url");
    assert_eq!(
        signing.load(&tampered, NOW).await,
        Err(MediaSignError::Forbidden)
    );

    let (before, after) = response.url.split_once("kid=").expect("kid");
    let (_, rest) = after.split_once('&').expect("query");
    let wrong_kid = MediaUrl::parse(&format!("{before}kid=messaging:other&{rest}")).expect("url");
    assert_eq!(
        signing.load(&wrong_kid, NOW).await,
        Err(MediaSignError::Forbidden)
    );

    let foreign_media = format!("cnt_{}", image.hyphenated());
    let foreign = format!(
        "https://media.flora-s.net/m/{foreign_media}?exp={}&kid=content:k&scope=public&uid=&sig=AAAA",
        NOW + 60
    );
    let foreign = MediaUrl::parse(&foreign).expect("foreign url");
    assert_eq!(
        signing.load(&foreign, NOW).await,
        Err(MediaSignError::Forbidden)
    );
}

#[tokio::test]
async fn unknown_kind_literal_fails_closed() {
    let asset = MessagingAssetRow {
        kind: "sticker".into(),
        ..row("image", uuid(15))
    };
    let signing = signer(StubRepo::new(vec![asset]));
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request(media_id(uuid(15)), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Internal(
            "unknown messaging asset kind".into()
        ))
    );
}
