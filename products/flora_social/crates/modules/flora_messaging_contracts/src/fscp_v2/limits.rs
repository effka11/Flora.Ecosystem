//! Лимиты FCS-2 (`fscp_v2.md` §3.3/§7/§10/§11/§18; D20/D27/D42/D56/D60/D62/D65).
//!
//! Basis (D56): byte-лимиты считаются по canonical JSON UTF-8 **до** base64url/AEAD,
//! кроме `FSCP_V2_MAX_SESSION_STATE_BYTES` — это длина **encoded** строки
//! `ratchetStateBase64Url` (§10.1). Media-лимиты — верхняя граница **encrypted
//! stream length** (§11) и совпадают с pipeline-константами `MAX_*` (`flora-messaging`);
//! contracts не может ссылаться на них, потому что модуль зависит от contracts,
//! а не наоборот.

// ── Device bundle / enrollment §3.2–§3.3, D20/D30/D42 ───────────────────────

/// `UserDeviceKey` v2 ≤ 128 KiB canonical JSON.
pub const FSCP_V2_MAX_DEVICE_BUNDLE_BYTES: usize = 131_072;
/// One-time pre-keys в опубликованном bundle.
pub const FSCP_V2_MAX_ONE_TIME_PREKEYS: usize = 48;
/// Активных устройств на `(userUuid, keyEpochId)`.
pub const FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH: usize = 16;
/// Pending-устройств на `(userUuid, keyEpochId)`.
pub const FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH: usize = 16;
/// TTL pending-устройства — 24 ч.
pub const FSCP_V2_PENDING_DEVICE_TTL_SECONDS: u64 = 86_400;
/// `recipients` в `MessageEnvelopeV2` (D20).
pub const FSCP_V2_MAX_RECIPIENTS: usize = 32;

// ── Pre-key lease §3.3/§7, D27/D43 ──────────────────────────────────────────

/// TTL `reserved` OPK — 10 минут; далее `reserved → discarded`.
pub const FSCP_V2_RESERVED_PREKEY_TTL_SECONDS: u64 = 600;
/// Окно retained previous active bundle revisions для in-flight wire (D42).
pub const FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS: u64 = 1_800;

// ── Backup v2 §10.1–§10.2, D56/D62 ──────────────────────────────────────────

/// Outer `UserE2EKeyBackup`/`UserE2ERecoveryBackup` ≤ 12 MiB (server-enforced).
pub const FSCP_V2_MAX_BACKUP_BYTES: usize = 12 * 1024 * 1024;
/// Plaintext всех epochs ≤ 8 MiB (client-enforced); тот же потолок для суммарного
/// staged plaintext D2D subsets (post-G2, D64).
pub const FSCP_V2_MAX_BACKUP_PLAINTEXT_BYTES: usize = 8 * 1024 * 1024;
/// Один `keyEpochs[]` element plaintext ≤ 4 MiB.
pub const FSCP_V2_MAX_BACKUP_EPOCH_BYTES: usize = 4 * 1024 * 1024;
/// Один session: `ratchetStateBase64Url` ≤ 96 KiB **encoded** (D56/D62).
pub const FSCP_V2_MAX_SESSION_STATE_BYTES: usize = 96 * 1024;
/// Sessions на epoch.
pub const FSCP_V2_MAX_SESSIONS_PER_EPOCH: usize = 256;

// ── Ratchet §5.3/§10.1, D60 ─────────────────────────────────────────────────

/// Потолок skipped message keys на сессию.
pub const FSCP_V2_MAX_SKIPPED_KEYS: usize = 512;
/// Максимальный forward jump ratchet-цепочки.
pub const FSCP_V2_MAX_RATCHET_JUMP: usize = 512;

// ── Device-to-device recovery §10.4, D61/D65/D67 ────────────────────────────

/// `DeviceToDeviceRecoveryEnvelopeV2` ≤ 4 MiB canonical JSON outer.
pub const FSCP_V2_MAX_D2D_ENVELOPE_BYTES: usize = 4 * 1024 * 1024;
/// Plaintext одного epoch в D2D envelope ≤ 2 MiB; epoch неделим.
pub const FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES: usize = 2 * 1024 * 1024;

// ── Media §11 ───────────────────────────────────────────────────────────────

/// Image: encrypted stream ≤ 5 MiB (`MAX_MESSAGE_IMAGE_BYTES`).
pub const FSCP_V2_MAX_MEDIA_IMAGE_BYTES: usize = 5 * 1024 * 1024;
/// Voice: encrypted stream ≤ 14 MiB (`MAX_VOICE_ASSET_BYTES`).
pub const FSCP_V2_MAX_MEDIA_VOICE_BYTES: usize = 14 * 1024 * 1024;
/// Video: encrypted stream ≤ 36 MiB (`MAX_MESSAGE_VIDEO_BYTES`).
pub const FSCP_V2_MAX_MEDIA_VIDEO_BYTES: usize = 36 * 1024 * 1024;
