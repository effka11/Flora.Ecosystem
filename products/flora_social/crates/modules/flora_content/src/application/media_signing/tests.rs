//! Unit tests for the content media signer; no database — the seams are stubs.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use flora_shared::media_signing::InMemoryMediaSigningKeyRing;
use flora_users_contracts::{
    AccountSanctionStatus, BoxFuture, UserAvatarMedia, UserAvatarMediaBlob,
};
use media_signing_contracts::url::MediaUrl;
use media_signing_contracts::{MediaOwnerModule, MediaSignRequest, MediaSignScope};

use super::*;
use crate::application::post_access::{PostAccessService, PostMediaAccess, PostReadAccess};
use crate::infrastructure::repo::ContentMediaKindRow;

const NOW: i64 = 1_800_000_000;
const AUTHOR: Uuid = Uuid::from_u128(0xa11c_e001);
const VIEWER: Uuid = Uuid::from_u128(0xa11c_e002);
const POST: Uuid = Uuid::from_u128(0xa11c_e003);
const AVATAR_OWNER: Uuid = Uuid::from_u128(0xa11c_e0a1);

fn uuid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn media_id(uuid: Uuid) -> String {
    format!("cnt_{}", uuid.hyphenated())
}

fn host() -> MediaSigningHost {
    MediaSigningHost::new(
        Arc::new(InMemoryMediaSigningKeyRing::from_seed(
            "content:test-1",
            [7_u8; 32],
        )),
        "https://media.flora-s.net",
    )
}

struct StubRepo {
    rows: Vec<ContentMediaKindRow>,
    bytes: HashMap<Uuid, MediaByte>,
    calls: AtomicUsize,
}

impl StubRepo {
    fn new(rows: Vec<ContentMediaKindRow>) -> Self {
        Self {
            rows,
            bytes: HashMap::new(),
            calls: AtomicUsize::new(0),
        }
    }

    fn with_bytes(mut self, uuid: Uuid, content_type: &str) -> Self {
        self.bytes.insert(
            uuid,
            MediaByte {
                data: vec![1, 2, 3],
                content_type: content_type.to_string(),
            },
        );
        self
    }
}

impl ContentMediaSigningRepository for StubRepo {
    fn content_media_kinds(
        &self,
        uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<ContentMediaKindRow>, String>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let rows = self
            .rows
            .iter()
            .filter(|row| uuids.contains(&row.uuid))
            .cloned()
            .collect();
        Box::pin(async move { Ok(rows) })
    }

    fn media_bytes(
        &self,
        uuid: Uuid,
        _kind: ContentMediaKind,
    ) -> BoxFuture<'_, Result<Option<MediaByte>, String>> {
        let bytes = self.bytes.get(&uuid).cloned();
        Box::pin(async move { Ok(bytes) })
    }
}

struct StubAvatars {
    existing: Vec<Uuid>,
    owners: HashMap<Uuid, Uuid>,
    blobs: HashMap<Uuid, UserAvatarMediaBlob>,
    calls: AtomicUsize,
}

impl StubAvatars {
    fn new(existing: Vec<Uuid>) -> Self {
        let owners = existing
            .iter()
            .map(|avatar| (*avatar, AVATAR_OWNER))
            .collect();
        Self {
            existing,
            owners,
            blobs: HashMap::new(),
            calls: AtomicUsize::new(0),
        }
    }
}

impl UserAvatarMedia for StubAvatars {
    fn by_uuid(
        &self,
        avatar_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<UserAvatarMediaBlob>, String>> {
        let blob = self.blobs.get(&avatar_uuid).cloned();
        Box::pin(async move { Ok(blob) })
    }

    fn owner_user_uuid(&self, avatar_uuid: Uuid) -> BoxFuture<'_, Result<Option<Uuid>, String>> {
        let owner = self.owners.get(&avatar_uuid).copied();
        Box::pin(async move { Ok(owner) })
    }

    fn existing_uuids(&self, avatar_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let ids = avatar_uuids
            .iter()
            .copied()
            .filter(|uuid| self.existing.contains(uuid))
            .collect();
        Box::pin(async move { Ok(ids) })
    }
}

struct StubAccess {
    access: HashMap<Uuid, PostMediaAccess>,
    calls: AtomicUsize,
}

struct StubSanctions {
    blocked: Vec<Uuid>,
}

impl StubSanctions {
    fn none() -> Self {
        Self {
            blocked: Vec::new(),
        }
    }

    fn blocking(blocked: Vec<Uuid>) -> Self {
        Self { blocked }
    }
}

impl AccountSanctionStatus for StubSanctions {
    fn is_blocked(&self, user_uuid: Uuid) -> BoxFuture<'_, Result<bool, String>> {
        let blocked = self.blocked.contains(&user_uuid);
        Box::pin(async move { Ok(blocked) })
    }

    fn blocked_among(&self, user_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
        let blocked: Vec<Uuid> = user_uuids
            .iter()
            .copied()
            .filter(|uuid| self.blocked.contains(uuid))
            .collect();
        Box::pin(async move { Ok(blocked) })
    }
}

impl StubAccess {
    fn new(access: HashMap<Uuid, PostMediaAccess>) -> Self {
        Self {
            access,
            calls: AtomicUsize::new(0),
        }
    }
}

impl ContentPostAccess for StubAccess {
    fn resolve_many(
        &self,
        post_uuids: &[Uuid],
        _viewer: Option<Uuid>,
    ) -> BoxFuture<'_, Result<HashMap<Uuid, PostMediaAccess>, String>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let access = post_uuids
            .iter()
            .filter_map(|post| self.access.get(post).map(|value| (*post, *value)))
            .collect();
        Box::pin(async move { Ok(access) })
    }
}

fn service(
    rows: Vec<ContentMediaKindRow>,
    avatars: Vec<Uuid>,
    access: HashMap<Uuid, PostMediaAccess>,
) -> ContentMediaSigning {
    let bytes = rows
        .iter()
        .map(|row| {
            (
                row.uuid,
                MediaByte {
                    data: vec![1, 2, 3],
                    content_type: "image/webp".to_string(),
                },
            )
        })
        .collect();
    ContentMediaSigning::new(
        Arc::new(StubRepo {
            rows,
            bytes,
            calls: AtomicUsize::new(0),
        }),
        Arc::new(StubAvatars::new(avatars)),
        Arc::new(StubAccess::new(access)),
        Arc::new(StubSanctions::none()),
        host(),
    )
}

fn public_service(image: Uuid) -> ContentMediaSigning {
    service(
        vec![ContentMediaKindRow {
            uuid: image,
            kind: "post_image".into(),
            post_uuid: Some(POST),
        }],
        Vec::new(),
        HashMap::from([(
            POST,
            PostMediaAccess {
                access: PostReadAccess::Public,
                author_user_uuid: Some(AUTHOR),
            },
        )]),
    )
}

fn request(media_id: String, scope: MediaSignScope, ttl_seconds: u32) -> MediaSignRequest {
    MediaSignRequest {
        media_id,
        scope,
        ttl_seconds,
    }
}

#[tokio::test]
async fn public_post_image_signs_empty_uid_and_loads_bytes() {
    let image = uuid(1);
    let signing = public_service(image);
    let response = signing
        .sign(
            None,
            &request(media_id(image), MediaSignScope::Public, 60),
            NOW,
        )
        .await
        .expect("sign");
    assert_eq!(response.owner_module, MediaOwnerModule::Content);
    assert_eq!(response.exp, NOW + 60);
    assert!(response.kid.starts_with("content:"));

    let url = MediaUrl::parse(&response.url).expect("url");
    assert_eq!(url.claims().user_id(), "");
    assert_eq!(url.claims().scope(), MediaSignScope::Public);
    let byte = signing.load(&url, NOW).await.expect("load").expect("bytes");
    assert_eq!(byte.content_type, "image/webp");
}

#[tokio::test]
async fn unknown_foreign_and_malformed_ids_fail_closed() {
    let signing = public_service(uuid(1));
    assert_eq!(
        signing
            .sign(
                None,
                &request(
                    format!("cnt_{}", uuid(77).hyphenated()),
                    MediaSignScope::Public,
                    60
                ),
                NOW
            )
            .await,
        Err(MediaSignError::NotFound)
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request("msg_x".into(), MediaSignScope::Public, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request("cnt_not-a-uuid".into(), MediaSignScope::Public, 60),
                NOW
            )
            .await,
        Err(MediaSignError::NotFound)
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request(
                    format!("cnt_{}", uuid(1).simple()),
                    MediaSignScope::Public,
                    60
                ),
                NOW
            )
            .await,
        Err(MediaSignError::NotFound),
        "non-canonical uuid spelling is not a media id"
    );
}

#[tokio::test]
async fn ambiguous_uuid_is_not_resolved_by_precedence() {
    let image = uuid(1);
    let signing = service(
        vec![ContentMediaKindRow {
            uuid: image,
            kind: "post_image".into(),
            post_uuid: Some(POST),
        }],
        vec![image],
        HashMap::from([(
            POST,
            PostMediaAccess {
                access: PostReadAccess::Public,
                author_user_uuid: Some(AUTHOR),
            },
        )]),
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request(media_id(image), MediaSignScope::Public, 60),
                NOW
            )
            .await,
        Err(MediaSignError::NotFound)
    );
}

#[tokio::test]
async fn private_member_media_rejects_public_scope_and_anonymous_user_scope() {
    let video = uuid(2);
    let signing = service(
        vec![ContentMediaKindRow {
            uuid: video,
            kind: "post_video".into(),
            post_uuid: Some(POST),
        }],
        Vec::new(),
        HashMap::from([(
            POST,
            PostMediaAccess {
                access: PostReadAccess::PrivateMember,
                author_user_uuid: Some(AUTHOR),
            },
        )]),
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request(media_id(video), MediaSignScope::Public, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request(media_id(video), MediaSignScope::Public, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request(media_id(video), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden),
        "scope=user without a requester has no uid"
    );

    let response = signing
        .sign(
            Some(VIEWER),
            &request(media_id(video), MediaSignScope::User, 300),
            NOW,
        )
        .await
        .expect("private member sign");
    let url = MediaUrl::parse(&response.url).expect("url");
    assert_eq!(url.claims().user_id(), AUTHOR.to_string());
}

#[tokio::test]
async fn denied_access_is_forbidden() {
    let image = uuid(3);
    let signing = service(
        vec![ContentMediaKindRow {
            uuid: image,
            kind: "post_image".into(),
            post_uuid: Some(POST),
        }],
        Vec::new(),
        HashMap::from([(
            POST,
            PostMediaAccess {
                access: PostReadAccess::Denied,
                author_user_uuid: None,
            },
        )]),
    );
    assert_eq!(
        signing
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
}

#[tokio::test]
async fn avatar_kinds_are_public_and_user_scope_uses_the_requester() {
    let avatar = uuid(4);
    let signing = service(Vec::new(), vec![avatar], HashMap::new());

    let public = signing
        .sign(
            None,
            &request(media_id(avatar), MediaSignScope::Public, 60),
            NOW,
        )
        .await
        .expect("public avatar");
    assert_eq!(
        MediaUrl::parse(&public.url)
            .expect("url")
            .claims()
            .user_id(),
        ""
    );

    assert_eq!(
        signing
            .sign(
                None,
                &request(media_id(avatar), MediaSignScope::User, 60),
                NOW
            )
            .await,
        Err(MediaSignError::Forbidden)
    );
    let user = signing
        .sign(
            Some(VIEWER),
            &request(media_id(avatar), MediaSignScope::User, 60),
            NOW,
        )
        .await
        .expect("user-scoped avatar");
    assert_eq!(
        MediaUrl::parse(&user.url).expect("url").claims().user_id(),
        VIEWER.to_string()
    );
}

#[tokio::test]
async fn ttl_caps_are_enforced_per_scope() {
    let image = uuid(5);
    let signing = public_service(image);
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
    assert_eq!(
        signing
            .sign(
                None,
                &request(media_id(image), MediaSignScope::Public, 3601),
                NOW
            )
            .await,
        Err(MediaSignError::InvalidRequest(
            "ttlSeconds exceeds the scope cap"
        ))
    );
    assert!(
        signing
            .sign(
                Some(VIEWER),
                &request(media_id(image), MediaSignScope::User, 300),
                NOW
            )
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn tampered_expired_and_wrong_kid_urls_are_forbidden() {
    let image = uuid(6);
    let signing = public_service(image);
    let response = signing
        .sign(
            None,
            &request(media_id(image), MediaSignScope::Public, 60),
            NOW,
        )
        .await
        .expect("sign");
    let url = MediaUrl::parse(&response.url).expect("url");

    assert_eq!(
        signing.load(&url, NOW + 60 + 60).await,
        Err(MediaSignError::Forbidden)
    );
    assert!(
        signing.load(&url, NOW + 60 + 59).await.is_ok(),
        "accepted clock skew is 60 s"
    );

    let tampered = MediaUrl::parse(&response.url.replacen("sig=", "sig=A", 1)).expect("url");
    assert_eq!(
        signing.load(&tampered, NOW).await,
        Err(MediaSignError::Forbidden)
    );

    let (before, after) = response.url.split_once("kid=").expect("kid");
    let (_, rest) = after.split_once('&').expect("query");
    let wrong_kid = MediaUrl::parse(&format!("{before}kid=content:other&{rest}")).expect("url");
    assert_eq!(
        signing.load(&wrong_kid, NOW).await,
        Err(MediaSignError::Forbidden)
    );

    let foreign_media = format!("msg_{}", uuid(9).hyphenated());
    let messaging = format!(
        "https://media.flora-s.net/m/{foreign_media}?exp={}&kid=messaging:k&scope=user&uid={}&sig=AAAA",
        NOW + 60,
        VIEWER
    );
    let foreign = MediaUrl::parse(&messaging).expect("foreign url");
    assert_eq!(
        signing.load(&foreign, NOW).await,
        Err(MediaSignError::Forbidden)
    );
}

#[tokio::test]
async fn batch_is_positional_bounded_and_fails_whole_response() {
    let image = uuid(10);
    let poster = uuid(11);
    let avatar = uuid(12);
    let rows = vec![
        ContentMediaKindRow {
            uuid: image,
            kind: "post_image".into(),
            post_uuid: Some(POST),
        },
        ContentMediaKindRow {
            uuid: poster,
            kind: "poster".into(),
            post_uuid: Some(POST),
        },
    ];
    let access = HashMap::from([(
        POST,
        PostMediaAccess {
            access: PostReadAccess::Public,
            author_user_uuid: Some(AUTHOR),
        },
    )]);
    let repo = Arc::new(StubRepo::new(rows).with_bytes(POST, "image/webp"));
    let avatars = Arc::new(StubAvatars::new(vec![avatar]));
    let access_stub = Arc::new(StubAccess::new(access));
    let signing = ContentMediaSigning::new(
        repo.clone(),
        avatars.clone(),
        access_stub.clone(),
        Arc::new(StubSanctions::none()),
        host(),
    );

    let requests = vec![
        request(media_id(poster), MediaSignScope::Public, 60),
        request(media_id(image), MediaSignScope::Public, 60),
        request(media_id(avatar), MediaSignScope::Public, 60),
    ];
    let response = signing
        .sign_batch(None, &requests, NOW)
        .await
        .expect("batch");
    assert_eq!(response.items.len(), 3);
    for (item, request) in response.items.iter().zip(&requests) {
        let url = MediaUrl::parse(&item.url).expect("url");
        assert_eq!(url.claims().media_id(), request.media_id);
        assert_eq!(item.exp, url.exp());
    }
    assert_eq!(repo.calls.load(Ordering::SeqCst), 1, "one kind query");
    assert_eq!(avatars.calls.load(Ordering::SeqCst), 1, "one avatar query");
    assert_eq!(
        access_stub.calls.load(Ordering::SeqCst),
        1,
        "one access query"
    );

    let mixed = vec![
        requests[0].clone(),
        request(
            format!("msg_{}", uuid(13).hyphenated()),
            MediaSignScope::Public,
            60,
        ),
    ];
    assert_eq!(
        signing.sign_batch(None, &mixed, NOW).await,
        Err(MediaSignError::Forbidden)
    );

    let unknown = vec![request(
        format!("cnt_{}", uuid(99).hyphenated()),
        MediaSignScope::Public,
        60,
    )];
    assert_eq!(
        signing.sign_batch(None, &unknown, NOW).await,
        Err(MediaSignError::NotFound)
    );
}

#[tokio::test]
async fn user_avatar_bytes_come_from_the_users_port() {
    let avatar = uuid(14);
    let repo = Arc::new(StubRepo::new(Vec::new()));
    let mut avatars = StubAvatars::new(vec![avatar]);
    avatars.blobs.insert(
        avatar,
        UserAvatarMediaBlob {
            data: vec![9, 9],
            content_type: "image/png".into(),
        },
    );
    let signing = ContentMediaSigning::new(
        repo,
        Arc::new(avatars),
        Arc::new(StubAccess::new(HashMap::new())),
        Arc::new(StubSanctions::none()),
        host(),
    );
    let response = signing
        .sign(
            None,
            &request(media_id(avatar), MediaSignScope::Public, 60),
            NOW,
        )
        .await
        .expect("sign");
    let url = MediaUrl::parse(&response.url).expect("url");
    let byte = signing.load(&url, NOW).await.expect("load").expect("bytes");
    assert_eq!(byte.content_type, "image/png");
    assert_eq!(byte.data, vec![9, 9]);
}

#[tokio::test]
async fn blocked_avatar_owner_is_neither_signable_nor_loadable() {
    let avatar = uuid(15);
    let repo = Arc::new(StubRepo::new(Vec::new()));
    let access = Arc::new(StubAccess::new(HashMap::new()));
    let open = ContentMediaSigning::new(
        repo.clone(),
        Arc::new(StubAvatars::new(vec![avatar])),
        access.clone(),
        Arc::new(StubSanctions::none()),
        host(),
    );
    let response = open
        .sign(
            None,
            &request(media_id(avatar), MediaSignScope::Public, 60),
            NOW,
        )
        .await
        .expect("sign before block");
    let url = MediaUrl::parse(&response.url).expect("url");

    let blocked = ContentMediaSigning::new(
        repo,
        Arc::new(StubAvatars::new(vec![avatar])),
        access,
        Arc::new(StubSanctions::blocking(vec![AVATAR_OWNER])),
        host(),
    );
    assert_eq!(
        blocked
            .sign(
                None,
                &request(media_id(avatar), MediaSignScope::Public, 60),
                NOW,
            )
            .await,
        Err(MediaSignError::NotFound)
    );
    let batch = blocked
        .sign_batch(
            None,
            &[request(media_id(avatar), MediaSignScope::Public, 60)],
            NOW,
        )
        .await;
    assert!(matches!(batch, Err(MediaSignError::NotFound)));
    assert_eq!(blocked.load(&url, NOW).await, Ok(None));
}

#[tokio::test]
async fn avatar_without_owner_row_is_hidden() {
    let avatar = uuid(16);
    let mut avatars = StubAvatars::new(vec![avatar]);
    avatars.owners.clear();
    let signing = ContentMediaSigning::new(
        Arc::new(StubRepo::new(Vec::new())),
        Arc::new(avatars),
        Arc::new(StubAccess::new(HashMap::new())),
        Arc::new(StubSanctions::none()),
        host(),
    );
    assert_eq!(
        signing
            .sign(
                None,
                &request(media_id(avatar), MediaSignScope::Public, 60),
                NOW,
            )
            .await,
        Err(MediaSignError::NotFound)
    );
}

#[test]
fn production_access_service_implements_the_batch_trait() {
    fn assert_trait<T: ContentPostAccess>() {}
    assert_trait::<PostAccessService>();
}
