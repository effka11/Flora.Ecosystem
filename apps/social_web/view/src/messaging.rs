#![forbid(unsafe_code)]
//! Messaging-origin `/messages` view (`origin_bridge.md` §1–§3).
//!
//! The page is SSR-only and carries no hydration payload. It renders the
//! shell-owned chrome, the localized connection state and the chat skeleton:
//! conversation list, thread and the locked-composer panel. The `chat` wasm
//! entry installs the origin-bridge handshake and fills the list/thread from
//! `/api/messaging/*` through the shell bridge (P6-2f).
//!
//! The composer stays locked in this slice: reading is real, writing needs the
//! FSCP unlock. The page never reads cookies and the shell origin the entry must
//! talk to is a render attribute, never a hydration payload.

use crate::i18n::{self, I18nError, Locale};

/// Route key used in `data-flora-route` and browser evidence.
pub const MESSAGING_ROUTE_KEY: &str = "messages";

/// `<main>` attribute with the shell origin the entry validates messages from.
pub const SHELL_ORIGIN_ATTR: &str = "data-flora-shell-origin";

/// Document attribute carrying the bridge phase for tests/telemetry.
pub const BRIDGE_STATE_ATTR: &str = "data-flora-bridge";

/// Document attribute carrying the realtime phase for tests/telemetry.
pub const REALTIME_STATE_ATTR: &str = "data-flora-realtime";

/// No live connection has been attempted yet.
pub const REALTIME_OFF: &str = "off";
/// The entry is opening the shell event stream.
pub const REALTIME_CONNECTING: &str = "connecting";
/// The shell event stream is open and delivering frames.
pub const REALTIME_LIVE: &str = "live";
/// The stream closed; a reconnect is scheduled with backoff.
pub const REALTIME_RETRY: &str = "retry";

/// Document attribute carrying the FSCP unlock phase for tests/telemetry.
pub const UNLOCK_STATE_ATTR: &str = "data-flora-unlock";

/// `<main>` attribute with the unlock idle lease, seconds (`origin_bridge.md` §3).
pub const IDLE_LEASE_ATTR: &str = "data-flora-idle-seconds";

/// Longest unlock idle lease the entry accepts, seconds (`origin_bridge.md` §3).
pub const IDLE_LEASE_SECONDS: u32 = 300;

/// Node whose text is the localized connection state.
pub const BRIDGE_STATUS_ID: &str = "flora-bridge-status";

/// Node showing the unread count after the bridge token works.
pub const BRIDGE_UNREAD_ID: &str = "flora-bridge-unread";

/// Bridge phases the entry may publish.
pub const BRIDGE_WAITING: &str = "waiting";
/// Ticket exchanged, proxy reachable.
pub const BRIDGE_CONNECTED: &str = "connected";
/// The shell sent `bridge:lock`/`bridge:logout`.
pub const BRIDGE_LOCKED: &str = "locked";
/// Handshake or proxy failed; the user reopens chat from Flora.
pub const BRIDGE_ERROR: &str = "error";

/// No unlock attempt has finished yet.
pub const UNLOCK_WAITING: &str = "waiting";
/// A resolve or password restore is running.
pub const UNLOCK_WORKING: &str = "working";
/// Keys are open: reading and writing are available.
pub const UNLOCK_READY: &str = "ready";
/// Keys are open, but the server is unreachable: reading only.
pub const UNLOCK_DEGRADED: &str = "degraded";
/// The unlock form asks for the account password (idle unlock or retry).
pub const UNLOCK_NEEDS_PASSWORD: &str = "needs-password";
/// This browser is registered pending and waits for a trusted device.
pub const UNLOCK_PENDING: &str = "pending-approval";
/// A trusted device approved this browser; the password finishes the recovery.
pub const UNLOCK_RECOVERY: &str = "recovery";
/// The account is in the `recovering` FSM; only trusted-device recovery proceeds.
pub const UNLOCK_RECOVERING: &str = "recovering";
/// The key backup did not open with the password (changed password or a
/// legacy passphrase; Android `backup_unreadable`).
pub const UNLOCK_BACKUP_UNREADABLE: &str = "backup-unreadable";
/// The account has E2E state but no password backup to restore.
pub const UNLOCK_NO_BACKUP: &str = "no-backup";
/// The idle lease closed the keys; the bridge token itself is still alive.
pub const UNLOCK_IDLE: &str = "idle";
/// Keys are unavailable in this browser (no account hint, no sign-in password
/// handoff or a stale password); the chat stays readable without a dialog.
pub const UNLOCK_UNAVAILABLE: &str = "unavailable";
/// Unlock failed; a retry may help.
pub const UNLOCK_ERROR: &str = "error";

/// Localized labels the entry repaints the status node with.
pub const LABEL_CONNECTED_ATTR: &str = "data-flora-label-connected";
/// `bridge:lock` / `bridge:logout` label.
pub const LABEL_LOCKED_ATTR: &str = "data-flora-label-locked";
/// Handshake failure label.
pub const LABEL_ERROR_ATTR: &str = "data-flora-label-error";
/// Preview text of an FSCP message the page cannot decrypt yet.
pub const LABEL_LOCKED_PREVIEW_ATTR: &str = "data-flora-label-locked-preview";
/// Attachment-only message text.
pub const LABEL_ATTACHMENT_ATTR: &str = "data-flora-label-attachment";
/// Visually-hidden sender prefix of the viewer's own message.
pub const LABEL_SENDER_ME_ATTR: &str = "data-flora-label-sender-me";
/// Visually-hidden sender prefix of the peer's message.
pub const LABEL_SENDER_THEM_ATTR: &str = "data-flora-label-sender-them";
/// Conversation header status while the peer is online.
pub const LABEL_STATUS_ONLINE_ATTR: &str = "data-flora-label-status-online";
/// Conversation header status while the peer is offline.
pub const LABEL_STATUS_OFFLINE_ATTR: &str = "data-flora-label-status-offline";
/// Accessible name of one unread badge in the conversation list.
pub const LABEL_UNREAD_ATTR: &str = "data-flora-label-unread";
/// Unlock panel status while the resolve runs.
pub const LABEL_UNLOCK_WAITING_ATTR: &str = "data-flora-label-unlock-waiting";
/// Unlock panel status while a resolve/password restore runs.
pub const LABEL_UNLOCKING_ATTR: &str = "data-flora-label-unlocking";
/// Unlock panel status once keys are open.
pub const LABEL_UNLOCK_READY_ATTR: &str = "data-flora-label-unlock-ready";
/// Unlock panel status when only reading is available.
pub const LABEL_UNLOCK_DEGRADED_ATTR: &str = "data-flora-label-unlock-degraded";
/// Unlock panel status when the password is required.
pub const LABEL_UNLOCK_NEEDS_ATTR: &str = "data-flora-label-unlock-needs";
/// Unlock panel error when the key backup did not open.
pub const LABEL_UNLOCK_BACKUP_UNREADABLE_ATTR: &str = "data-flora-label-unlock-backup-unreadable";
/// Unlock panel status when no backup exists to restore.
pub const LABEL_UNLOCK_NO_BACKUP_ATTR: &str = "data-flora-label-unlock-no-backup";
/// Unlock panel status after the idle lease closed the keys.
pub const LABEL_UNLOCK_IDLE_ATTR: &str = "data-flora-label-unlock-idle";
/// Unlock panel status when the shell named no account.
pub const LABEL_UNLOCK_UNAVAILABLE_ATTR: &str = "data-flora-label-unlock-unavailable";
/// Unlock panel status for a terminal failure.
pub const LABEL_UNLOCK_ERROR_ATTR: &str = "data-flora-label-unlock-error";
/// Password field label.
pub const LABEL_PASSWORD_ATTR: &str = "data-flora-label-password";
/// Unlock submit button label.
pub const LABEL_UNLOCK_SUBMIT_ATTR: &str = "data-flora-label-unlock-submit";
/// Composer field label.
pub const LABEL_COMPOSER_LABEL_ATTR: &str = "data-flora-label-composer";
/// Composer send button label.
pub const LABEL_COMPOSER_SEND_ATTR: &str = "data-flora-label-composer-send";
/// Empty-message error.
pub const LABEL_COMPOSER_EMPTY_ATTR: &str = "data-flora-label-composer-empty";
/// Send failure error.
pub const LABEL_COMPOSER_ERROR_ATTR: &str = "data-flora-label-composer-error";
/// The recipient has no encryption key yet.
pub const LABEL_COMPOSER_PEER_NO_KEYS_ATTR: &str = "data-flora-label-composer-peer-no-keys";
/// Voice-message preview in the conversation list and the thread fallback.
pub const LABEL_VOICE_PREVIEW_ATTR: &str = "data-flora-label-voice-preview";
/// Composer control that starts a voice recording.
pub const LABEL_VOICE_RECORD_ATTR: &str = "data-flora-label-voice-record";
/// Recording control that stops and sends.
pub const LABEL_VOICE_STOP_ATTR: &str = "data-flora-label-voice-stop";
/// Recording control that discards the take.
pub const LABEL_VOICE_CANCEL_ATTR: &str = "data-flora-label-voice-cancel";
/// Recording status template (`Recording {duration}`); the entry formats it.
pub const LABEL_VOICE_RECORDING_ATTR: &str = "data-flora-label-voice-recording";
/// Play control of a voice bubble.
pub const LABEL_VOICE_PLAY_ATTR: &str = "data-flora-label-voice-play";
/// Pause control of a voice bubble.
pub const LABEL_VOICE_PAUSE_ATTR: &str = "data-flora-label-voice-pause";
/// Status while an encrypted take is uploaded and sent.
pub const LABEL_VOICE_SENDING_ATTR: &str = "data-flora-label-voice-sending";
/// Microphone permission was denied.
pub const LABEL_VOICE_DENIED_ATTR: &str = "data-flora-label-voice-denied";
/// The browser has no recorder/media capture.
pub const LABEL_VOICE_UNSUPPORTED_ATTR: &str = "data-flora-label-voice-unsupported";
/// The take exceeded the server duration/byte limit.
pub const LABEL_VOICE_TOO_LONG_ATTR: &str = "data-flora-label-voice-too-long";
/// The asset could not be fetched, decrypted or played.
pub const LABEL_VOICE_UNAVAILABLE_ATTR: &str = "data-flora-label-voice-unavailable";
/// Photo-message preview in the conversation list and the thread fallback.
pub const LABEL_PHOTO_PREVIEW_ATTR: &str = "data-flora-label-photo-preview";
/// Composer control that opens the photo picker.
pub const LABEL_PHOTO_PICK_ATTR: &str = "data-flora-label-photo-pick";
/// Control that fetches and opens one photo bubble.
pub const LABEL_PHOTO_LOAD_ATTR: &str = "data-flora-label-photo-load";
/// The picked file is larger than the upload ceiling.
pub const LABEL_PHOTO_TOO_LARGE_ATTR: &str = "data-flora-label-photo-too-large";
/// The picked file is not an image this shell can decode.
pub const LABEL_PHOTO_UNSUPPORTED_ATTR: &str = "data-flora-label-photo-unsupported";
/// The photo asset could not be fetched, decrypted or decoded.
pub const LABEL_PHOTO_UNAVAILABLE_ATTR: &str = "data-flora-label-photo-unavailable";
/// Open-photo control of one collage cell (`{index}`/`{count}`).
pub const LABEL_PHOTO_LOAD_ITEM_ATTR: &str = "data-flora-label-photo-load-item";
/// Hidden cell label of one collage cell (`{index}`/`{count}`).
pub const LABEL_PHOTO_PREVIEW_ITEM_ATTR: &str = "data-flora-label-photo-preview-item";
/// Send-staged-photo control label.
pub const LABEL_PHOTO_SEND_ATTR: &str = "data-flora-label-photo-send";
/// Send-staged-photos template (`{count}`).
pub const LABEL_PHOTO_SEND_MANY_ATTR: &str = "data-flora-label-photo-send-many";
/// Remove-staged-photo control label.
pub const LABEL_PHOTO_REMOVE_ATTR: &str = "data-flora-label-photo-remove";
/// Staged-photo cap template (`{count}`).
pub const LABEL_PHOTO_LIMIT_ATTR: &str = "data-flora-label-photo-limit";
/// Video-message preview in the conversation list and the thread fallback.
pub const LABEL_VIDEO_PREVIEW_ATTR: &str = "data-flora-label-video-preview";
/// Composer control that opens the video picker.
pub const LABEL_VIDEO_PICK_ATTR: &str = "data-flora-label-video-pick";
/// Control that fetches and opens one video bubble.
pub const LABEL_VIDEO_LOAD_ATTR: &str = "data-flora-label-video-load";
/// The picked file is larger than the upload ceiling.
pub const LABEL_VIDEO_TOO_LARGE_ATTR: &str = "data-flora-label-video-too-large";
/// The picked video is longer than the message limit.
pub const LABEL_VIDEO_TOO_LONG_ATTR: &str = "data-flora-label-video-too-long";
/// The picked file is not a video this shell can decode or re-encode.
pub const LABEL_VIDEO_UNSUPPORTED_ATTR: &str = "data-flora-label-video-unsupported";
/// The video asset could not be fetched, decrypted or opened.
pub const LABEL_VIDEO_UNAVAILABLE_ATTR: &str = "data-flora-label-video-unavailable";
/// Share button text.
pub const LABEL_SHARE_ATTR: &str = "data-flora-label-share";
/// Accessible name of the share button.
pub const LABEL_SHARE_TITLE_ATTR: &str = "data-flora-label-share-title";
/// Share progress line while the card is drawn.
pub const LABEL_SHARE_WORKING_ATTR: &str = "data-flora-label-share-working";
/// Share success line.
pub const LABEL_SHARE_SAVED_ATTR: &str = "data-flora-label-share-saved";
/// Share failure line.
pub const LABEL_SHARE_ERROR_ATTR: &str = "data-flora-label-share-error";
/// Conversation-list page control.
pub const LABEL_MORE_CONVERSATIONS_ATTR: &str = "data-flora-label-more-conversations";
/// Thread older-page control.
pub const LABEL_MORE_MESSAGES_ATTR: &str = "data-flora-label-more-messages";
/// Trusted-devices section title.
pub const LABEL_DEVICES_TITLE_ATTR: &str = "data-flora-label-devices-title";
/// Trusted-devices section intro.
pub const LABEL_DEVICES_INTRO_ATTR: &str = "data-flora-label-devices-intro";
/// Trusted-devices reload control.
pub const LABEL_DEVICES_REFRESH_ATTR: &str = "data-flora-label-devices-refresh";
/// Trusted-devices empty list line.
pub const LABEL_DEVICES_EMPTY_ATTR: &str = "data-flora-label-devices-empty";
/// Device status `Active`.
pub const LABEL_DEVICES_ACTIVE_ATTR: &str = "data-flora-label-devices-active";
/// Device status `Pending`.
pub const LABEL_DEVICES_PENDING_ATTR: &str = "data-flora-label-devices-pending";
/// Device status `Revoked`.
pub const LABEL_DEVICES_REVOKED_ATTR: &str = "data-flora-label-devices-revoked";
/// Marker of the device that opened this page.
pub const LABEL_DEVICES_CURRENT_ATTR: &str = "data-flora-label-devices-current";
/// Approve control of a pending device.
pub const LABEL_DEVICES_APPROVE_ATTR: &str = "data-flora-label-devices-approve";
/// Approve control while the request runs.
pub const LABEL_DEVICES_APPROVING_ATTR: &str = "data-flora-label-devices-approving";
/// Approve success line.
pub const LABEL_DEVICES_APPROVED_ATTR: &str = "data-flora-label-devices-approved";
/// Device registry failure line.
pub const LABEL_DEVICES_ERROR_ATTR: &str = "data-flora-label-devices-error";
/// The page has no registered device row to show.
pub const LABEL_DEVICES_UNAVAILABLE_ATTR: &str = "data-flora-label-devices-unavailable";
/// This device is pending and cannot approve itself.
pub const LABEL_DEVICES_PENDING_SELF_ATTR: &str = "data-flora-label-devices-pending-self";
/// Fingerprint line of one device (`{fingerprint}`).
pub const LABEL_DEVICES_FINGERPRINT_ATTR: &str = "data-flora-label-devices-fingerprint";
/// Approve confirmation question (`{fingerprint}`).
pub const LABEL_DEVICES_CONFIRM_APPROVE_ATTR: &str = "data-flora-label-devices-confirm-approve";
/// Cancel control of a confirmation step.
pub const LABEL_DEVICES_CANCEL_ATTR: &str = "data-flora-label-devices-cancel";
/// Control that delivers the recovery envelope to an active device.
pub const LABEL_DEVICES_RECOVERY_ATTR: &str = "data-flora-label-devices-recovery";
/// Recovery-delivery control while the request runs.
pub const LABEL_DEVICES_RECOVERY_SENDING_ATTR: &str = "data-flora-label-devices-recovery-sending";
/// Recovery-delivery confirmation question (`{name}`).
pub const LABEL_DEVICES_RECOVERY_CONFIRM_ATTR: &str = "data-flora-label-devices-recovery-confirm";
/// Recovery-delivery success line (`{expires}`).
pub const LABEL_DEVICES_RECOVERY_SENT_ATTR: &str = "data-flora-label-devices-recovery-sent";
/// Recovery-delivery failure line.
pub const LABEL_DEVICES_RECOVERY_ERROR_ATTR: &str = "data-flora-label-devices-recovery-error";
/// Control that gives this browser its own device key.
pub const LABEL_DEVICES_CONVERT_ATTR: &str = "data-flora-label-devices-convert";
/// Conversion control while the request runs.
pub const LABEL_DEVICES_CONVERTING_ATTR: &str = "data-flora-label-devices-converting";
/// Why the conversion control is offered.
pub const LABEL_DEVICES_CONVERT_HINT_ATTR: &str = "data-flora-label-devices-convert-hint";
/// Conversion success line.
pub const LABEL_DEVICES_CONVERTED_ATTR: &str = "data-flora-label-devices-converted";
/// Target-side recovery block title control.
pub const LABEL_RECOVERY_ACTION_ATTR: &str = "data-flora-label-recovery-action";
/// Why the target-side recovery block is shown.
pub const LABEL_RECOVERY_HINT_ATTR: &str = "data-flora-label-recovery-hint";
/// Status while the pending registration runs.
pub const LABEL_RECOVERY_STARTING_ATTR: &str = "data-flora-label-recovery-starting";
/// Waiting status with a `{fingerprint}` placeholder.
pub const LABEL_RECOVERY_WAITING_ATTR: &str = "data-flora-label-recovery-waiting";
/// Manual approval-check control.
pub const LABEL_RECOVERY_CHECK_ATTR: &str = "data-flora-label-recovery-check";
/// Status once a trusted device approved this browser.
pub const LABEL_RECOVERY_APPROVED_ATTR: &str = "data-flora-label-recovery-approved";
/// Submit label of the finish-recovery form.
pub const LABEL_RECOVERY_FINISH_ATTR: &str = "data-flora-label-recovery-finish";
/// Status while the recovery completion runs.
pub const LABEL_RECOVERY_FINISHING_ATTR: &str = "data-flora-label-recovery-finishing";
/// The account has no key backup to recover from.
pub const LABEL_RECOVERY_NO_BACKUP_ATTR: &str = "data-flora-label-recovery-no-backup";
/// The pending registry row was not approved.
pub const LABEL_RECOVERY_REJECTED_ATTR: &str = "data-flora-label-recovery-rejected";
/// The recovery key has not been delivered yet.
pub const LABEL_RECOVERY_KEY_MISSING_ATTR: &str = "data-flora-label-recovery-key-missing";
/// The recovery key failed verification.
pub const LABEL_RECOVERY_KEY_REJECTED_ATTR: &str = "data-flora-label-recovery-key-rejected";
/// The finish-recovery password is empty.
pub const LABEL_RECOVERY_NO_PASSWORD_ATTR: &str = "data-flora-label-recovery-no-password";
/// Recovery could not be started.
pub const LABEL_RECOVERY_ERROR_ATTR: &str = "data-flora-label-recovery-error";
/// Recovery could not be finished.
pub const LABEL_RECOVERY_COMPLETE_ERROR_ATTR: &str = "data-flora-label-recovery-complete-error";
/// Status of the `recovering` account FSM.
pub const LABEL_RECOVERY_RECOVERING_ATTR: &str = "data-flora-label-recovery-recovering";
/// Display name this browser registers under.
pub const LABEL_RECOVERY_DEVICE_NAME_ATTR: &str = "data-flora-label-recovery-device-name";

/// Conversation list container.
pub const CONVERSATIONS_ID: &str = "flora-chat-conversations";
/// Conversation list empty state.
pub const LIST_EMPTY_ID: &str = "flora-chat-list-empty";
/// Next conversation-page control under the list.
pub const CONVERSATIONS_MORE_ID: &str = "flora-chat-conversations-more";
/// Thread container.
pub const THREAD_ID: &str = "flora-chat-thread";
/// Older thread-page control above the thread.
pub const THREAD_MORE_ID: &str = "flora-chat-thread-more";
/// Back-to-list control of the chat header (Next `messagesChatHeaderBackBtn`).
pub const THREAD_BACK_ID: &str = "flora-chat-thread-back";
/// Thread empty state (`select a conversation`).
pub const THREAD_EMPTY_ID: &str = "flora-chat-thread-empty";
/// Selected peer header (avatar, name/handle, online status) above the thread.
pub const PEER_HEADER_ID: &str = "flora-chat-peer-header";
/// Avatar of the selected peer.
pub const PEER_AVATAR_ID: &str = "flora-chat-peer-avatar";
/// Display name of the selected peer.
pub const PEER_NAME_ID: &str = "flora-chat-peer-name";
/// Selected peer username without the leading `@`.
pub const PEER_HANDLE_ID: &str = "flora-chat-peer-handle";
/// Selected peer online status line.
pub const PEER_STATUS_ID: &str = "flora-chat-peer-status";
/// Data-loading failure line.
pub const CHAT_ERROR_ID: &str = "flora-chat-error";
/// Retry button revealed with the failure line.
pub const CHAT_RETRY_ID: &str = "flora-chat-retry";
/// Unlock panel container.
pub const UNLOCK_ID: &str = "flora-chat-unlock";
/// Unlock panel status line.
pub const UNLOCK_STATUS_ID: &str = "flora-chat-unlock-status";
/// Password form inside the unlock panel.
pub const UNLOCK_FORM_ID: &str = "flora-chat-unlock-form";
/// Password input.
pub const UNLOCK_PASSWORD_ID: &str = "flora-chat-unlock-password";
/// Unlock submit button.
pub const UNLOCK_SUBMIT_ID: &str = "flora-chat-unlock-submit";
/// Unlock error line.
pub const UNLOCK_ERROR_ID: &str = "flora-chat-unlock-error";
/// Target-side trusted-device recovery block inside the unlock panel.
pub const RECOVERY_ID: &str = "flora-chat-recovery";
/// Recovery block status line.
pub const RECOVERY_STATUS_ID: &str = "flora-chat-recovery-status";
/// Recovery block failure line.
pub const RECOVERY_ERROR_ID: &str = "flora-chat-recovery-error";
/// Recovery block start-enrollment control.
pub const RECOVERY_START_ID: &str = "flora-chat-recovery-start";
/// Recovery block manual approval-check control.
pub const RECOVERY_CHECK_ID: &str = "flora-chat-recovery-check";
/// Hidden node carrying the target-side recovery labels.
pub const RECOVERY_LABELS_ID: &str = "flora-chat-recovery-labels";
/// Action attribute of the recovery controls.
pub const RECOVERY_ACTION_ATTR: &str = "data-recovery-action";
/// Start-enrollment action of the recovery block.
pub const RECOVERY_ACTION_START: &str = "start";
/// Manual approval-check action of a waiting browser.
pub const RECOVERY_ACTION_CHECK: &str = "check";
/// Trusted-devices section container.
pub const DEVICES_ID: &str = "flora-chat-devices";
/// Trusted-devices status line.
pub const DEVICES_STATUS_ID: &str = "flora-chat-devices-status";
/// Trusted-devices list.
pub const DEVICES_LIST_ID: &str = "flora-chat-devices-list";
/// Trusted-devices reload control.
pub const DEVICES_REFRESH_ID: &str = "flora-chat-devices-refresh";
/// Control that gives this browser its own device key (`P6-2z`).
pub const DEVICES_CONVERT_ID: &str = "flora-chat-devices-convert";
/// Explains why the conversion control is offered.
pub const DEVICES_CONVERT_HINT_ID: &str = "flora-chat-devices-convert-hint";
/// Trusted-devices failure line.
pub const DEVICES_ERROR_ID: &str = "flora-chat-devices-error";
/// Hidden node carrying the trusted-devices labels.
pub const DEVICES_LABELS_ID: &str = "flora-chat-devices-labels";
/// Hidden node carrying the per-browser identity labels.
pub const DEVICES_CONVERT_LABELS_ID: &str = "flora-chat-devices-convert-labels";

/// Document attribute carrying the device-registry phase for tests/telemetry.
pub const DEVICE_STATE_ATTR: &str = "data-flora-devices";
/// No resolve or registry read has finished yet.
pub const DEVICE_OFF: &str = "off";
/// The entry is registering or reading the device list.
pub const DEVICE_ENROLLING: &str = "enrolling";
/// This device is registered and trusted.
pub const DEVICE_ACTIVE: &str = "active";
/// This device is registered but waits for an approve from another active one.
pub const DEVICE_PENDING_SELF: &str = "pending-self";
/// This device is revoked in the epoch.
pub const DEVICE_REVOKED: &str = "revoked";
/// The epoch lists other devices and none carries this device's keys.
pub const DEVICE_FOREIGN: &str = "foreign";
/// The registry could not be read.
pub const DEVICE_UNAVAILABLE: &str = "unavailable";
/// Locked-composer panel (replaced by the composer when keys open).
pub const LOCKED_ID: &str = "flora-chat-locked";
/// Composer form.
pub const COMPOSER_ID: &str = "flora-chat-composer";
/// Composer textarea.
pub const COMPOSER_TEXT_ID: &str = "flora-chat-composer-text";
/// Composer send button.
pub const COMPOSER_SEND_ID: &str = "flora-chat-composer-send";
/// Composer voice-record button (revealed by the entry when capture works).
pub const COMPOSER_VOICE_ID: &str = "flora-chat-composer-voice";
/// Composer photo button that opens the picker.
pub const COMPOSER_PHOTO_ID: &str = "flora-chat-composer-photo";
/// Hidden file input the photo button clicks.
pub const COMPOSER_PHOTO_INPUT_ID: &str = "flora-chat-composer-photo-input";
/// Composer stage of the photos picked but not sent yet.
pub const PHOTO_STAGE_ID: &str = "flora-chat-photo-stage";
/// Preview grid inside the photo stage.
pub const PHOTO_STAGE_LIST_ID: &str = "flora-chat-photo-stage-list";
/// Send control of the photo stage.
pub const PHOTO_STAGE_SEND_ID: &str = "flora-chat-photo-stage-send";
/// Clear control of the photo stage.
pub const PHOTO_STAGE_CLEAR_ID: &str = "flora-chat-photo-stage-clear";
/// Composer video button that opens the picker.
pub const COMPOSER_VIDEO_ID: &str = "flora-chat-composer-video";
/// Hidden file input the video button clicks.
pub const COMPOSER_VIDEO_INPUT_ID: &str = "flora-chat-composer-video-input";
/// Recording panel below the composer.
pub const VOICE_PANEL_ID: &str = "flora-chat-voice-panel";
/// Live level meter of the active take (decorative).
pub const VOICE_METER_ID: &str = "flora-chat-voice-meter";
/// Recording status line (timer / sending).
pub const VOICE_STATUS_ID: &str = "flora-chat-voice-status";
/// Stop-and-send control of the recording panel.
pub const VOICE_STOP_ID: &str = "flora-chat-voice-stop";
/// Discard control of the recording panel.
pub const VOICE_CANCEL_ID: &str = "flora-chat-voice-cancel";
/// Composer error line.
pub const COMPOSER_ERROR_ID: &str = "flora-chat-composer-error";
/// Hidden node carrying the voice labels (the main label node is at the
/// Leptos 26-attribute cap).
pub const VOICE_LABELS_ID: &str = "flora-chat-voice-labels";
/// Hidden node carrying the photo labels; it has its own node because the
/// bridge/unlock label node is already at the Leptos attribute cap.
pub const PHOTO_LABELS_ID: &str = "flora-chat-photo-labels";
/// Hidden node carrying the video labels; separate for the same attribute cap.
pub const VIDEO_LABELS_ID: &str = "flora-chat-video-labels";
/// Hidden node carrying the share labels.
pub const SHARE_LABELS_ID: &str = "flora-chat-share-labels";
/// Share status line below the thread.
pub const SHARE_STATUS_ID: &str = "flora-chat-share-status";
/// Hidden node carrying the unlock/composer labels.
///
/// Leptos/tachys caps one element at 26 attributes, so the chat labels are
/// split between `<main>` (chrome/bridge) and this node.
pub const LABELS_ID: &str = "flora-chat-labels";

/// Conversation search field.
pub const SEARCH_ID: &str = "flora-chat-search";
/// Document attribute carrying the active layout phase (`list` or `chat`).
pub const CHAT_VIEW_ATTR: &str = "data-flora-chat-view";
/// Full-width conversation list without a selected thread.
pub const CHAT_VIEW_LIST: &str = "list";
/// Thread pane with the conversation list hidden (Next swaps the list out).
pub const CHAT_VIEW_CHAT: &str = "chat";
pub const SEARCH_PLACEHOLDER: &str = "Поиск чатов и сообщений";

/// Everything the SSR page needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagingContent {
    /// Negotiated locale.
    pub locale: Locale,
    /// Page title (`<title>` and H1 share it).
    pub title: String,
    /// Meta description.
    pub description: String,
    /// Skip-link label.
    pub skip_label: String,
    /// Initial connection state.
    pub waiting_label: String,
    /// Connected state label for the entry.
    pub connected_label: String,
    /// Locked state label for the entry.
    pub locked_label: String,
    /// Failure state label for the entry.
    pub error_label: String,
    /// Accessible name of the unread badge.
    pub unread_label: String,
    /// Conversation list heading.
    pub list_title: String,
    /// Chat-folders group label.
    pub folders_title: String,
    /// Thread heading.
    pub thread_title: String,
    /// Empty conversation list.
    pub list_empty: String,
    /// Empty thread before a conversation is selected.
    pub select_conversation: String,
    /// Locked composer heading.
    pub locked_title: String,
    /// Locked composer explanation.
    pub locked_body: String,
    /// Unlock panel heading.
    pub unlock_title: String,
    /// Unlock panel explanation.
    pub unlock_body: String,
    /// Password field label.
    pub password_label: String,
    /// Unlock submit label.
    pub unlock_submit: String,
    /// Initial unlock status.
    pub unlock_waiting: String,
    /// Unlock status while a resolve runs.
    pub unlocking: String,
    /// Unlock status once keys are open.
    pub unlock_ready: String,
    /// Unlock status when only reading is available.
    pub unlock_degraded: String,
    /// Unlock status when the password is required.
    pub unlock_needs: String,
    /// Unlock error when the key backup did not open.
    pub unlock_backup_unreadable: String,
    /// Unlock status when no backup exists to restore.
    pub unlock_no_backup: String,
    /// Unlock status after the idle lease closed the keys.
    pub unlock_idle: String,
    /// Unlock status when the shell named no account.
    pub unlock_unavailable: String,
    /// Unlock status for a terminal failure.
    pub unlock_error: String,
    /// Composer field label.
    pub composer_label: String,
    /// Composer send label.
    pub composer_send: String,
    /// Empty-message error.
    pub composer_empty: String,
    /// Send failure error.
    pub composer_error: String,
    /// The recipient has no encryption key yet.
    pub composer_peer_no_keys: String,
    /// Voice-message preview and thread fallback label.
    pub voice_preview: String,
    /// Start-recording control label.
    pub voice_record: String,
    /// Stop-and-send control label.
    pub voice_stop: String,
    /// Discard control label.
    pub voice_cancel: String,
    /// Recording status template with a `{duration}` placeholder.
    pub voice_recording: String,
    /// Play control label.
    pub voice_play: String,
    /// Pause control label.
    pub voice_pause: String,
    /// Sending status label.
    pub voice_sending: String,
    /// Microphone denied label.
    pub voice_denied: String,
    /// Unsupported browser label.
    pub voice_unsupported: String,
    /// Too long take label.
    pub voice_too_long: String,
    /// Asset unavailable label.
    pub voice_unavailable: String,
    /// Photo-message preview and thread fallback label.
    pub photo_preview: String,
    /// Composer photo-picker control label.
    pub photo_pick: String,
    /// Control label of one not-yet-opened photo bubble.
    pub photo_load: String,
    /// The picked photo is too large.
    pub photo_too_large: String,
    /// The picked photo format cannot be decoded.
    pub photo_unsupported: String,
    /// The photo asset could not be opened.
    pub photo_unavailable: String,
    /// Heading of the staged-photo grid.
    pub photo_stage: String,
    /// Send-staged-photo control label.
    pub photo_send: String,
    /// Send-staged-photos template with a `{count}` placeholder.
    pub photo_send_many: String,
    /// Clear-staged-photos control label.
    pub photo_clear: String,
    /// Remove one staged photo.
    pub photo_remove: String,
    /// Staged-photo cap template with a `{count}` placeholder.
    pub photo_limit: String,
    /// Open control of one collage cell with `{index}`/`{count}`.
    pub photo_load_item: String,
    /// Hidden cell label of one collage cell with `{index}`/`{count}`.
    pub photo_preview_item: String,
    /// Video-message preview and thread fallback label.
    pub video_preview: String,
    /// Composer video-picker control label.
    pub video_pick: String,
    /// Control label of one not-yet-opened video bubble.
    pub video_load: String,
    /// The picked video is too large.
    pub video_too_large: String,
    /// The picked video is longer than the message limit.
    pub video_too_long: String,
    /// The picked video format cannot be decoded or re-encoded.
    pub video_unsupported: String,
    /// The video asset could not be opened.
    pub video_unavailable: String,
    /// Share button text.
    pub share: String,
    /// Accessible name of the share button.
    pub share_title: String,
    /// Share progress line.
    pub share_working: String,
    /// Share success line.
    pub share_saved: String,
    /// Share failure line.
    pub share_error: String,
    /// Conversation-list page control.
    pub more_conversations: String,
    /// Thread older-page control.
    pub more_messages: String,
    /// Trusted-devices heading.
    pub devices_title: String,
    /// Trusted-devices explanation.
    pub devices_intro: String,
    /// Trusted-devices reload control.
    pub devices_refresh: String,
    /// Empty trusted-devices list.
    pub devices_empty: String,
    /// Device status `Active`.
    pub devices_active: String,
    /// Device status `Pending`.
    pub devices_pending: String,
    /// Device status `Revoked`.
    pub devices_revoked: String,
    /// Marker of the current device.
    pub devices_current: String,
    /// Approve control label.
    pub devices_approve: String,
    /// Approve control while the request runs.
    pub devices_approving: String,
    /// Approve success line.
    pub devices_approved: String,
    /// Registry failure line.
    pub devices_error: String,
    /// No registered device row for this page.
    pub devices_unavailable: String,
    /// This device is pending and cannot approve itself.
    pub devices_pending_self: String,
    /// Fingerprint line of one device with a `{fingerprint}` placeholder.
    pub devices_fingerprint: String,
    /// Approve confirmation question with a `{fingerprint}` placeholder.
    pub devices_confirm_approve: String,
    /// Cancel control of a confirmation step.
    pub devices_cancel: String,
    /// Control label that delivers the recovery envelope.
    pub devices_recovery: String,
    /// Recovery-delivery control while the request runs.
    pub devices_recovery_sending: String,
    /// Recovery-delivery confirmation question with a `{name}` placeholder.
    pub devices_recovery_confirm: String,
    /// Recovery-delivery success line with an `{expires}` placeholder.
    pub devices_recovery_sent: String,
    /// Recovery-delivery failure line.
    pub devices_recovery_error: String,
    /// Control that gives this browser its own device key.
    pub devices_convert: String,
    /// Conversion control while the request runs.
    pub devices_converting: String,
    /// Why the conversion control is offered.
    pub devices_convert_hint: String,
    /// Conversion success line.
    pub devices_converted: String,
    /// Start-recovery control label.
    pub recovery_action: String,
    /// Why the recovery block is shown.
    pub recovery_hint: String,
    /// Status while the pending registration runs.
    pub recovery_starting: String,
    /// Waiting status with a `{fingerprint}` placeholder.
    pub recovery_waiting: String,
    /// Manual approval-check control.
    pub recovery_check: String,
    /// Status once a trusted device approved this browser.
    pub recovery_approved: String,
    /// Submit label of the finish-recovery form.
    pub recovery_finish: String,
    /// Status while the recovery completion runs.
    pub recovery_finishing: String,
    /// The account has no key backup to recover from.
    pub recovery_no_backup: String,
    /// The pending registry row was not approved.
    pub recovery_rejected: String,
    /// The recovery key has not been delivered yet.
    pub recovery_key_missing: String,
    /// The recovery key failed verification.
    pub recovery_key_rejected: String,
    /// The finish-recovery password is empty.
    pub recovery_no_password: String,
    /// Recovery could not be started.
    pub recovery_error: String,
    /// Recovery could not be finished.
    pub recovery_complete_error: String,
    /// Status of the `recovering` account FSM.
    pub recovery_recovering: String,
    /// Display name this browser registers under.
    pub recovery_device_name: String,
    /// Preview text of an undecrypted FSCP message.
    pub locked_preview: String,
    /// Data-loading failure line.
    pub load_error: String,
    /// Retry button label.
    pub retry: String,
    /// Sender prefix of the viewer's own message.
    pub sender_me: String,
    /// Sender prefix of the peer's message.
    pub sender_them: String,
    /// Conversation header status while the peer is online.
    pub status_online: String,
    /// Conversation header status while the peer is offline.
    pub status_offline: String,
    /// Attachment-only message text.
    pub attachment_label: String,
    /// No-JavaScript note.
    pub noscript: String,
    /// Shell origin the entry posts tickets to and validates `postMessage` from.
    pub shell_origin: String,
}

impl MessagingContent {
    /// Resolves the localized page content.
    ///
    /// # Errors
    ///
    /// Returns [`I18nError`] when a catalog key is missing.
    pub fn resolve(locale: Locale, shell_origin: &str) -> Result<Self, I18nError> {
        let message = |key: &str| i18n::message(locale, key, &[]);
        Ok(Self {
            locale,
            title: message("messaging.title")?,
            description: message("messaging.description")?,
            skip_label: message("messaging.skip")?,
            waiting_label: message("messaging.status.waiting")?,
            connected_label: message("messaging.status.connected")?,
            locked_label: message("messaging.status.locked")?,
            error_label: message("messaging.status.error")?,
            unread_label: message("messaging.unread.label")?,
            list_title: message("messaging.chat.list_title")?,
            folders_title: message("chat.folders.title")?,
            thread_title: message("messaging.chat.thread_title")?,
            list_empty: message("messaging.chat.list_empty")?,
            select_conversation: message("messaging.chat.select")?,
            locked_title: message("messaging.chat.locked_title")?,
            locked_body: message("messaging.chat.locked_body")?,
            unlock_title: message("messaging.chat.unlock.title")?,
            unlock_body: message("messaging.chat.unlock.body")?,
            password_label: message("messaging.chat.unlock.password")?,
            unlock_submit: message("messaging.chat.unlock.submit")?,
            unlock_waiting: message("messaging.chat.unlock.waiting")?,
            unlocking: message("messaging.chat.unlock.unlocking")?,
            unlock_ready: message("messaging.chat.unlock.ready")?,
            unlock_degraded: message("messaging.chat.unlock.degraded")?,
            unlock_needs: message("messaging.chat.unlock.needs_password")?,
            unlock_backup_unreadable: message("messaging.chat.unlock.backup_unreadable")?,
            unlock_no_backup: message("messaging.chat.unlock.no_backup")?,
            unlock_idle: message("messaging.chat.unlock.idle")?,
            unlock_unavailable: message("messaging.chat.unlock.unavailable")?,
            unlock_error: message("messaging.chat.unlock.error")?,
            composer_label: message("messaging.chat.composer.label")?,
            composer_send: message("messaging.chat.composer.send")?,
            composer_empty: message("messaging.chat.composer.empty")?,
            composer_error: message("messaging.chat.composer.error")?,
            composer_peer_no_keys: message("messaging.chat.composer.peer_no_keys")?,
            voice_preview: message("messaging.chat.voice.preview")?,
            voice_record: message("messaging.chat.voice.record")?,
            voice_stop: message("messaging.chat.voice.stop")?,
            voice_cancel: message("messaging.chat.voice.cancel")?,
            voice_recording: i18n::template(locale, "messaging.chat.voice.recording")?,
            voice_play: message("messaging.chat.voice.play")?,
            voice_pause: message("messaging.chat.voice.pause")?,
            voice_sending: message("messaging.chat.voice.sending")?,
            voice_denied: message("messaging.chat.voice.denied")?,
            voice_unsupported: message("messaging.chat.voice.unsupported")?,
            voice_too_long: message("messaging.chat.voice.too_long")?,
            voice_unavailable: message("messaging.chat.voice.unavailable")?,
            photo_preview: message("messaging.chat.photo.preview")?,
            photo_pick: message("messaging.chat.photo.pick")?,
            photo_load: message("messaging.chat.photo.load")?,
            photo_too_large: message("messaging.chat.photo.too_large")?,
            photo_unsupported: message("messaging.chat.photo.unsupported")?,
            photo_unavailable: message("messaging.chat.photo.unavailable")?,
            photo_stage: message("messaging.chat.photo.stage")?,
            photo_send: message("messaging.chat.photo.send")?,
            photo_send_many: i18n::template(locale, "messaging.chat.photo.send_many")?,
            photo_clear: message("messaging.chat.photo.clear")?,
            photo_remove: message("messaging.chat.photo.remove")?,
            photo_limit: i18n::template(locale, "messaging.chat.photo.limit")?,
            photo_load_item: i18n::template(locale, "messaging.chat.photo.load_item")?,
            photo_preview_item: i18n::template(locale, "messaging.chat.photo.preview_item")?,
            video_preview: message("messaging.chat.video.preview")?,
            video_pick: message("messaging.chat.video.pick")?,
            video_load: message("messaging.chat.video.load")?,
            video_too_large: message("messaging.chat.video.too_large")?,
            video_too_long: message("messaging.chat.video.too_long")?,
            video_unsupported: message("messaging.chat.video.unsupported")?,
            video_unavailable: message("messaging.chat.video.unavailable")?,
            share: message("messaging.chat.share")?,
            share_title: message("messaging.chat.share_title")?,
            share_working: message("messaging.chat.share_working")?,
            share_saved: message("messaging.chat.share_saved")?,
            share_error: message("messaging.chat.share_error")?,
            more_conversations: message("messaging.chat.more_conversations")?,
            more_messages: message("messaging.chat.more_messages")?,
            devices_title: message("messaging.chat.devices.title")?,
            devices_intro: message("messaging.chat.devices.intro")?,
            devices_refresh: message("messaging.chat.devices.refresh")?,
            devices_empty: message("messaging.chat.devices.empty")?,
            devices_active: message("messaging.chat.devices.status.active")?,
            devices_pending: message("messaging.chat.devices.status.pending")?,
            devices_revoked: message("messaging.chat.devices.status.revoked")?,
            devices_current: message("messaging.chat.devices.current")?,
            devices_approve: message("messaging.chat.devices.approve")?,
            devices_approving: message("messaging.chat.devices.approving")?,
            devices_approved: message("messaging.chat.devices.approved")?,
            devices_error: message("messaging.chat.devices.error")?,
            devices_unavailable: message("messaging.chat.devices.unavailable")?,
            devices_pending_self: message("messaging.chat.devices.pending_self")?,
            devices_fingerprint: i18n::template(locale, "messaging.chat.devices.fingerprint")?,
            devices_confirm_approve: i18n::template(
                locale,
                "messaging.chat.devices.confirm_approve",
            )?,
            devices_cancel: message("messaging.chat.devices.cancel")?,
            devices_recovery: message("messaging.chat.devices.recovery")?,
            devices_recovery_sending: message("messaging.chat.devices.recovery_sending")?,
            devices_recovery_confirm: i18n::template(
                locale,
                "messaging.chat.devices.recovery_confirm",
            )?,
            devices_recovery_sent: i18n::template(locale, "messaging.chat.devices.recovery_sent")?,
            devices_recovery_error: message("messaging.chat.devices.recovery_error")?,
            devices_convert: message("messaging.chat.devices.convert")?,
            devices_converting: message("messaging.chat.devices.converting")?,
            devices_convert_hint: message("messaging.chat.devices.convert_hint")?,
            devices_converted: message("messaging.chat.devices.converted")?,
            recovery_action: message("messaging.chat.recovery.action")?,
            recovery_hint: message("messaging.chat.recovery.hint")?,
            recovery_starting: message("messaging.chat.recovery.starting")?,
            recovery_waiting: i18n::template(locale, "messaging.chat.recovery.waiting")?,
            recovery_check: message("messaging.chat.recovery.check")?,
            recovery_approved: message("messaging.chat.recovery.approved")?,
            recovery_finish: message("messaging.chat.recovery.finish")?,
            recovery_finishing: message("messaging.chat.recovery.finishing")?,
            recovery_no_backup: message("messaging.chat.recovery.no_backup")?,
            recovery_rejected: message("messaging.chat.recovery.rejected")?,
            recovery_key_missing: message("messaging.chat.recovery.key_missing")?,
            recovery_key_rejected: message("messaging.chat.recovery.key_rejected")?,
            recovery_no_password: message("messaging.chat.recovery.no_password")?,
            recovery_error: message("messaging.chat.recovery.error")?,
            recovery_complete_error: message("messaging.chat.recovery.complete_error")?,
            recovery_recovering: message("messaging.chat.recovery.recovering")?,
            recovery_device_name: message("messaging.chat.recovery.device_name")?,
            locked_preview: message("messaging.chat.locked_preview")?,
            load_error: message("messaging.chat.load_error")?,
            retry: message("messaging.chat.retry")?,
            sender_me: message("messaging.chat.sender_me")?,
            sender_them: message("messaging.chat.sender_them")?,
            status_online: message("messaging.chat.status.online")?,
            status_offline: message("messaging.chat.status.offline")?,
            attachment_label: message("messaging.chat.attachment")?,
            noscript: message("messaging.chat.noscript")?,
            shell_origin: shell_origin.to_string(),
        })
    }
}

/// SSR body: chat skeleton with the bridge contract.
///
/// The renderer injects this string into `<body>`; the shell document skeleton
/// owns `<head>`, CSP and the loader script tag. The chat entry fills
/// [`CONVERSATIONS_ID`] and [`THREAD_ID`]; the localized labels it needs are
/// plain `data-flora-label-*` attributes on `<main>`, so the entry has no second
/// copy of the catalog.
#[cfg(feature = "leptos-ssr")]
#[must_use]
pub fn body_html(content: MessagingContent) -> String {
    use leptos::prelude::*;

    let waiting_label = content.waiting_label.clone();
    let unread_label = content.unread_label.clone();
    let list_title = content.list_title.clone();
    let list_empty = content.list_empty.clone();
    let thread_title = content.thread_title.clone();
    let select_conversation = content.select_conversation.clone();
    let locked_title = content.locked_title.clone();
    let locked_body = content.locked_body.clone();
    let password_label = content.password_label.clone();
    let unlock_submit = content.unlock_submit.clone();
    let unlock_title = content.unlock_title.clone();
    let unlock_waiting = content.unlock_waiting.clone();
    let unlocking = content.unlocking.clone();
    let unlock_ready = content.unlock_ready.clone();
    let unlock_degraded = content.unlock_degraded.clone();
    let unlock_needs = content.unlock_needs.clone();
    let unlock_backup_unreadable = content.unlock_backup_unreadable.clone();
    let unlock_no_backup = content.unlock_no_backup.clone();
    let unlock_idle = content.unlock_idle.clone();
    let unlock_unavailable = content.unlock_unavailable.clone();
    let unlock_error = content.unlock_error.clone();
    let composer_label = content.composer_label.clone();
    let composer_placeholder = content.composer_label.clone();
    let composer_send = content.composer_send.clone();
    let composer_empty = content.composer_empty.clone();
    let composer_error = content.composer_error.clone();
    let composer_peer_no_keys = content.composer_peer_no_keys.clone();
    let voice_preview = content.voice_preview.clone();
    let voice_record = content.voice_record.clone();
    let voice_stop = content.voice_stop.clone();
    let voice_cancel = content.voice_cancel.clone();
    let voice_record_control = content.voice_record.clone();
    let photo_pick_control = content.photo_pick.clone();
    let voice_stop_control = content.voice_stop.clone();
    let voice_cancel_control = content.voice_cancel.clone();
    let voice_recording = content.voice_recording.clone();
    let voice_play = content.voice_play.clone();
    let voice_pause = content.voice_pause.clone();
    let voice_sending = content.voice_sending.clone();
    let voice_denied = content.voice_denied.clone();
    let voice_unsupported = content.voice_unsupported.clone();
    let voice_too_long = content.voice_too_long.clone();
    let voice_unavailable = content.voice_unavailable.clone();
    let photo_preview = content.photo_preview.clone();
    let photo_pick = content.photo_pick.clone();
    let photo_load = content.photo_load.clone();
    let photo_too_large = content.photo_too_large.clone();
    let photo_unsupported = content.photo_unsupported.clone();
    let photo_unavailable = content.photo_unavailable.clone();
    let photo_stage_title = content.photo_stage.clone();
    let photo_send = content.photo_send.clone();
    let photo_send_many = content.photo_send_many.clone();
    let photo_clear = content.photo_clear.clone();
    let photo_remove = content.photo_remove.clone();
    let photo_limit = content.photo_limit.clone();
    let photo_load_item = content.photo_load_item.clone();
    let photo_preview_item = content.photo_preview_item.clone();
    let video_preview = content.video_preview.clone();
    let video_pick = content.video_pick.clone();
    let video_load = content.video_load.clone();
    let video_too_large = content.video_too_large.clone();
    let video_too_long = content.video_too_long.clone();
    let video_unsupported = content.video_unsupported.clone();
    let video_unavailable = content.video_unavailable.clone();
    let video_pick_control = content.video_pick.clone();
    let share = content.share.clone();
    let share_title = content.share_title.clone();
    let share_working = content.share_working.clone();
    let share_saved = content.share_saved.clone();
    let share_error = content.share_error.clone();
    let more_conversations = content.more_conversations.clone();
    let more_messages = content.more_messages.clone();
    let devices_title = content.devices_title.clone();
    let devices_intro = content.devices_intro.clone();
    let devices_refresh = content.devices_refresh.clone();
    let devices_empty = content.devices_empty.clone();
    let devices_active = content.devices_active.clone();
    let devices_pending = content.devices_pending.clone();
    let devices_revoked = content.devices_revoked.clone();
    let devices_current = content.devices_current.clone();
    let devices_approve = content.devices_approve.clone();
    let devices_approving = content.devices_approving.clone();
    let devices_approved = content.devices_approved.clone();
    let devices_error = content.devices_error.clone();
    let devices_unavailable = content.devices_unavailable.clone();
    let devices_pending_self = content.devices_pending_self.clone();
    let devices_fingerprint = content.devices_fingerprint.clone();
    let devices_confirm_approve = content.devices_confirm_approve.clone();
    let devices_cancel = content.devices_cancel.clone();
    let devices_recovery = content.devices_recovery.clone();
    let devices_recovery_sending = content.devices_recovery_sending.clone();
    let devices_recovery_confirm = content.devices_recovery_confirm.clone();
    let devices_recovery_sent = content.devices_recovery_sent.clone();
    let devices_recovery_error = content.devices_recovery_error.clone();
    let devices_convert = content.devices_convert.clone();
    let devices_converting = content.devices_converting.clone();
    let devices_convert_hint = content.devices_convert_hint.clone();
    let devices_converted = content.devices_converted.clone();
    let recovery_action = content.recovery_action.clone();
    let recovery_hint = content.recovery_hint.clone();
    let recovery_starting = content.recovery_starting.clone();
    let recovery_waiting = content.recovery_waiting.clone();
    let recovery_check = content.recovery_check.clone();
    let recovery_approved = content.recovery_approved.clone();
    let recovery_finish = content.recovery_finish.clone();
    let recovery_finishing = content.recovery_finishing.clone();
    let recovery_no_backup = content.recovery_no_backup.clone();
    let recovery_rejected = content.recovery_rejected.clone();
    let recovery_key_missing = content.recovery_key_missing.clone();
    let recovery_key_rejected = content.recovery_key_rejected.clone();
    let recovery_no_password = content.recovery_no_password.clone();
    let recovery_error = content.recovery_error.clone();
    let recovery_complete_error = content.recovery_complete_error.clone();
    let recovery_recovering = content.recovery_recovering.clone();
    let recovery_device_name = content.recovery_device_name.clone();
    let load_error = content.load_error.clone();
    let retry = content.retry.clone();
    let noscript = content.noscript.clone();
    let shell_origin = content.shell_origin.clone();
    let connected_label = content.connected_label.clone();
    let locked_label = content.locked_label.clone();
    let error_label = content.error_label.clone();
    let locked_preview = content.locked_preview.clone();
    let sender_me = content.sender_me.clone();
    let sender_them = content.sender_them.clone();
    let status_online = content.status_online.clone();
    let status_offline = content.status_offline.clone();
    let attachment_label = content.attachment_label.clone();
    let unread_label_attr = content.unread_label.clone();

    view! {
        <main
            id="flora-main"
            class="flora-page flora-page--chat"
            tabindex="-1"
            data-flora-route=MESSAGING_ROUTE_KEY
            data-flora-shell-origin=shell_origin
            data-flora-bridge=BRIDGE_WAITING
            data-flora-realtime=REALTIME_OFF
            data-flora-unlock=UNLOCK_WAITING
            data-flora-idle-seconds=IDLE_LEASE_SECONDS.to_string()
            data-flora-label-connected=connected_label
            data-flora-label-locked=locked_label
            data-flora-label-error=error_label
            data-flora-label-locked-preview=locked_preview
            data-flora-label-attachment=attachment_label
            data-flora-label-sender-me=sender_me
            data-flora-label-sender-them=sender_them
            data-flora-label-status-online=status_online
            data-flora-label-status-offline=status_offline
            data-flora-label-unread=unread_label_attr
        >
            <div id=LABELS_ID hidden=true
                data-flora-label-unlock-waiting=unlock_waiting.clone()
                data-flora-label-unlocking=unlocking
                data-flora-label-unlock-ready=unlock_ready
                data-flora-label-unlock-degraded=unlock_degraded
                data-flora-label-unlock-needs=unlock_needs
                data-flora-label-unlock-backup-unreadable=unlock_backup_unreadable
                data-flora-label-unlock-no-backup=unlock_no_backup
                data-flora-label-unlock-idle=unlock_idle
                data-flora-label-unlock-unavailable=unlock_unavailable
                data-flora-label-unlock-error=unlock_error
                data-flora-label-password=password_label.clone()
                data-flora-label-unlock-submit=unlock_submit.clone()
                data-flora-label-composer=composer_label.clone()
                data-flora-label-composer-send=composer_send.clone()
                data-flora-label-composer-empty=composer_empty
                data-flora-label-composer-error=composer_error
                data-flora-label-composer-peer-no-keys=composer_peer_no_keys
                data-flora-label-more-conversations=more_conversations.clone()
                data-flora-label-more-messages=more_messages.clone()
            ></div>
            <div id=VOICE_LABELS_ID hidden=true
                data-flora-label-voice-preview=voice_preview
                data-flora-label-voice-record=voice_record
                data-flora-label-voice-stop=voice_stop
                data-flora-label-voice-cancel=voice_cancel
                data-flora-label-voice-recording=voice_recording
                data-flora-label-voice-play=voice_play
                data-flora-label-voice-pause=voice_pause
                data-flora-label-voice-sending=voice_sending
                data-flora-label-voice-denied=voice_denied
                data-flora-label-voice-unsupported=voice_unsupported
                data-flora-label-voice-too-long=voice_too_long
                data-flora-label-voice-unavailable=voice_unavailable
            ></div>
            <div id=PHOTO_LABELS_ID hidden=true
                data-flora-label-photo-preview=photo_preview
                data-flora-label-photo-pick=photo_pick
                data-flora-label-photo-load=photo_load
                data-flora-label-photo-too-large=photo_too_large
                data-flora-label-photo-unsupported=photo_unsupported
                data-flora-label-photo-unavailable=photo_unavailable
                data-flora-label-photo-send=photo_send.clone()
                data-flora-label-photo-send-many=photo_send_many
                data-flora-label-photo-remove=photo_remove
                data-flora-label-photo-limit=photo_limit
                data-flora-label-photo-load-item=photo_load_item
                data-flora-label-photo-preview-item=photo_preview_item
            ></div>
            <div id=VIDEO_LABELS_ID hidden=true
                data-flora-label-video-preview=video_preview
                data-flora-label-video-pick=video_pick
                data-flora-label-video-load=video_load
                data-flora-label-video-too-large=video_too_large
                data-flora-label-video-too-long=video_too_long
                data-flora-label-video-unsupported=video_unsupported
                data-flora-label-video-unavailable=video_unavailable
            ></div>
            <div id=SHARE_LABELS_ID hidden=true
                data-flora-label-share=share.clone()
                data-flora-label-share-title=share_title.clone()
                data-flora-label-share-working=share_working
                data-flora-label-share-saved=share_saved
                data-flora-label-share-error=share_error
            ></div>
            <div id=DEVICES_LABELS_ID hidden=true
                data-flora-label-devices-title=devices_title.clone()
                data-flora-label-devices-intro=devices_intro.clone()
                data-flora-label-devices-refresh=devices_refresh.clone()
                data-flora-label-devices-empty=devices_empty.clone()
                data-flora-label-devices-active=devices_active
                data-flora-label-devices-pending=devices_pending
                data-flora-label-devices-revoked=devices_revoked
                data-flora-label-devices-current=devices_current
                data-flora-label-devices-approve=devices_approve
                data-flora-label-devices-approving=devices_approving
                data-flora-label-devices-approved=devices_approved
                data-flora-label-devices-error=devices_error.clone()
                data-flora-label-devices-unavailable=devices_unavailable
                data-flora-label-devices-pending-self=devices_pending_self
                data-flora-label-devices-fingerprint=devices_fingerprint
                data-flora-label-devices-confirm-approve=devices_confirm_approve
                data-flora-label-devices-cancel=devices_cancel
                data-flora-label-devices-recovery=devices_recovery
                data-flora-label-devices-recovery-sending=devices_recovery_sending
                data-flora-label-devices-recovery-confirm=devices_recovery_confirm
                data-flora-label-devices-recovery-sent=devices_recovery_sent
                data-flora-label-devices-recovery-error=devices_recovery_error
            ></div>
            <div id=DEVICES_CONVERT_LABELS_ID hidden=true
                data-flora-label-devices-convert=devices_convert.clone()
                data-flora-label-devices-converting=devices_converting
                data-flora-label-devices-convert-hint=devices_convert_hint.clone()
                data-flora-label-devices-converted=devices_converted
            ></div>
            <div id=RECOVERY_LABELS_ID hidden=true
                data-flora-label-recovery-action=recovery_action.clone()
                data-flora-label-recovery-hint=recovery_hint
                data-flora-label-recovery-starting=recovery_starting
                data-flora-label-recovery-waiting=recovery_waiting
                data-flora-label-recovery-check=recovery_check.clone()
                data-flora-label-recovery-approved=recovery_approved
                data-flora-label-recovery-finish=recovery_finish
                data-flora-label-recovery-finishing=recovery_finishing
                data-flora-label-recovery-no-backup=recovery_no_backup
                data-flora-label-recovery-rejected=recovery_rejected
                data-flora-label-recovery-key-missing=recovery_key_missing
                data-flora-label-recovery-key-rejected=recovery_key_rejected
                data-flora-label-recovery-no-password=recovery_no_password
                data-flora-label-recovery-error=recovery_error
                data-flora-label-recovery-complete-error=recovery_complete_error
                data-flora-label-recovery-recovering=recovery_recovering
                data-flora-label-recovery-device-name=recovery_device_name
            ></div>
            <div class="flora-chat">
                <aside class="flora-chat__sidebar" aria-label=list_title>
                    <header class="flora-chat__sidebar-header">
                        <div class="flora-chat__search-wrap">
                            <div class="flora-chat__search">
                                <svg
                                    class="flora-chat__search-icon"
                                    viewBox="0 0 24 24"
                                    fill="currentColor"
                                    aria-hidden="true"
                                >
                                    <path d="M15.5 14h-.79l-.28-.27C15.41 12.59 16 11.11 16 9.5 16 5.91 13.09 3 9.5 3S3 5.91 3 9.5 5.91 16 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"></path>
                                </svg>
                                <input
                                    id=SEARCH_ID
                                    class="flora-chat__search-input"
                                    type="text"
                                    placeholder=SEARCH_PLACEHOLDER
                                    aria-label=SEARCH_PLACEHOLDER
                                    autocomplete="off"
                                />
                            </div>
                        </div>
                        <div class="flora-chat__dropdowns">
                            <div class="flora-chat__dropdown">
                                <button type="button" class="flora-chat__dropdown-btn">
                                    <span class="flora-chat__dropdown-left" aria-hidden="true"></span>
                                    <span class="flora-chat__dropdown-text">Последние</span>
                                    <span class="flora-chat__dropdown-right">
                                        <svg
                                            class="flora-chat__dropdown-icon"
                                            width="16"
                                            height="16"
                                            viewBox="0 0 24 24"
                                            fill="currentColor"
                                            aria-hidden="true"
                                        >
                                            <path d="M7 10l5 5 5-5z"></path>
                                        </svg>
                                    </span>
                                </button>
                            </div>
                            <div class="flora-chat__dropdown">
                                <button type="button" class="flora-chat__dropdown-btn">
                                    <span class="flora-chat__dropdown-left" aria-hidden="true"></span>
                                    <span class="flora-chat__dropdown-text">От всех</span>
                                    <span class="flora-chat__dropdown-right">
                                        <svg
                                            class="flora-chat__dropdown-icon"
                                            width="16"
                                            height="16"
                                            viewBox="0 0 24 24"
                                            fill="currentColor"
                                            aria-hidden="true"
                                        >
                                            <path d="M7 10l5 5 5-5z"></path>
                                        </svg>
                                    </span>
                                </button>
                            </div>
                        </div>
                        <div class="flora-chat__create-wrap">
                            <button
                                type="button"
                                class="flora-chat__create"
                                aria-label="Создать папку или группу"
                                aria-expanded="false"
                            >
                                <svg
                                    width="22"
                                    height="22"
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    stroke="currentColor"
                                    stroke-width="1.5"
                                    aria-hidden="true"
                                >
                                    <path d="M12 5v14M5 12h14" stroke-linecap="round"></path>
                                </svg>
                            </button>
                        </div>
                        <p id=BRIDGE_STATUS_ID class="flora-chat__bridge" role="status" aria-live="polite">
                            {waiting_label}
                        </p>
                        <p id=BRIDGE_UNREAD_ID class="flora-chat__unread" aria-label=unread_label hidden=true></p>
                    </header>
                    <div class="flora-chat__list-scroll">
                        <p id=LIST_EMPTY_ID class="flora-chat__empty">{list_empty}</p>
                        <ul id=CONVERSATIONS_ID class="flora-chat__conversations"></ul>
                        <button
                            id=CONVERSATIONS_MORE_ID
                            type="button"
                            class="flora-chat__more"
                            hidden=true
                        >
                            {more_conversations}
                        </button>
                    </div>
                    <section
                        id=DEVICES_ID
                        class="flora-chat__devices"
                        aria-labelledby="flora-chat-devices-title"
                        data-flora-devices=DEVICE_OFF
                        hidden=true
                    >
                        <h2 id="flora-chat-devices-title" class="flora-chat__heading">
                            {devices_title}
                        </h2>
                        <p class="flora-chat__devices-intro">{devices_intro}</p>
                        <p id=DEVICES_STATUS_ID role="status" aria-live="polite">
                            {devices_empty}
                        </p>
                        <ul id=DEVICES_LIST_ID class="flora-chat__devices-list"></ul>
                        <p id=DEVICES_CONVERT_HINT_ID class="flora-chat__devices-hint" hidden=true>
                            {devices_convert_hint}
                        </p>
                        <button
                            id=DEVICES_CONVERT_ID
                            type="button"
                            class="flora-chat__devices-convert"
                            hidden=true
                        >
                            {devices_convert}
                        </button>
                        <button
                            id=DEVICES_REFRESH_ID
                            type="button"
                            class="flora-chat__devices-refresh"
                        >
                            {devices_refresh}
                        </button>
                        <p id=DEVICES_ERROR_ID role="alert" hidden=true>{devices_error}</p>
                    </section>
                </aside>
                <section class="flora-chat__main" aria-labelledby="flora-chat-thread-title">
                    <header class="flora-chat__topbar">
                        <button
                            id=THREAD_BACK_ID
                            type="button"
                            class="flora-chat__back"
                            aria-label="Назад к списку чатов"
                            title="Назад"
                        >
                            <svg
                                width="18"
                                height="18"
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="1.5"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                                aria-hidden="true"
                            >
                                <path d="M15 18l-6-6 6-6"></path>
                            </svg>
                        </button>
                        <h2 id="flora-chat-thread-title" class="flora-chat__heading flora-chat__thread-title">
                            {thread_title}
                        </h2>
                        <div id=PEER_HEADER_ID class="flora-chat__peer" hidden=true>
                            <span id=PEER_AVATAR_ID class="flora-chat__peer-avatar" aria-hidden="true"></span>
                            <span class="flora-chat__peer-info">
                                <span class="flora-chat__peer-name-row">
                                    <span id=PEER_NAME_ID class="flora-chat__peer-name"></span>
                                    <span id=PEER_HANDLE_ID class="flora-chat__peer-handle" hidden=true></span>
                                </span>
                                <span id=PEER_STATUS_ID class="flora-chat__peer-status" role="status" hidden=true></span>
                            </span>
                        </div>
                        <button
                            id=THREAD_MORE_ID
                            type="button"
                            class="flora-chat__more"
                            hidden=true
                        >
                            {more_messages}
                        </button>
                    </header>
                    <p id=THREAD_EMPTY_ID class="flora-chat__empty flora-chat__thread-empty">
                        {select_conversation}
                    </p>
                    <ol id=THREAD_ID class="flora-chat__messages" tabindex="0"></ol>
                    <p
                        id=SHARE_STATUS_ID
                        class="flora-chat__share-status"
                        role="status"
                        aria-live="polite"
                        hidden=true
                    ></p>
                    <div class="flora-chat__dock">
                        <p id=CHAT_ERROR_ID class="flora-chat__error" role="alert" hidden=true>
                            {load_error.clone()}
                        </p>
                        <button id=CHAT_RETRY_ID type="button" class="flora-chat__retry" hidden=true>
                            {retry}
                        </button>
                        <section class="flora-chat__locked" id=LOCKED_ID aria-labelledby="flora-chat-locked-title">
                            <h3 id="flora-chat-locked-title" class="flora-chat__heading flora-chat__locked-title">
                                {locked_title}
                            </h3>
                            <p>{locked_body}</p>
                        </section>
                        <form id=COMPOSER_ID class="flora-chat__composer" hidden=true>
                            <section
                                id=PHOTO_STAGE_ID
                                class="flora-chat__photo-stage"
                                aria-labelledby="flora-chat-photo-stage-title"
                                hidden=true
                            >
                                <h3 id="flora-chat-photo-stage-title" class="flora-chat__heading flora-chat__photo-stage-title">
                                    {photo_stage_title}
                                </h3>
                                <ul id=PHOTO_STAGE_LIST_ID class="flora-chat__photo-stage-list"></ul>
                                <div class="flora-chat__photo-stage-actions">
                                    <button id=PHOTO_STAGE_SEND_ID type="button">
                                        {photo_send}
                                    </button>
                                    <button id=PHOTO_STAGE_CLEAR_ID type="button">
                                        {photo_clear}
                                    </button>
                                </div>
                            </section>
                            <div class="flora-chat__field">
                                <button
                                    id=COMPOSER_PHOTO_ID
                                    class="flora-chat__photo-pick"
                                    type="button"
                                    hidden=true
                                >
                                    <svg
                                        class="flora-chat__icon"
                                        viewBox="0 0 24 24"
                                        fill="currentColor"
                                        aria-hidden="true"
                                    >
                                        <path d="M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z"></path>
                                    </svg>
                                    <span class="flora-chat__sr">{photo_pick_control}</span>
                                </button>
                                <button
                                    id=COMPOSER_VIDEO_ID
                                    class="flora-chat__video-pick"
                                    type="button"
                                    hidden=true
                                >
                                    <svg
                                        class="flora-chat__icon"
                                        viewBox="0 0 24 24"
                                        fill="none"
                                        stroke="currentColor"
                                        stroke-width="1.5"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                        aria-hidden="true"
                                    >
                                        <rect x="3" y="6" width="13" height="12" rx="2"></rect>
                                        <path d="M16 10l5-3v10l-5-3v-4z"></path>
                                    </svg>
                                    <span class="flora-chat__sr">{video_pick_control}</span>
                                </button>
                                <label for=COMPOSER_TEXT_ID class="flora-chat__sr">{composer_label}</label>
                                <textarea
                                    id=COMPOSER_TEXT_ID
                                    class="flora-chat__input"
                                    rows="2"
                                    maxlength="4000"
                                    placeholder=composer_placeholder
                                    required=true
                                ></textarea>
                                <span class="flora-chat__sticker" aria-hidden="true">
                                    <svg
                                        viewBox="0 0 24 24"
                                        fill="none"
                                        stroke="currentColor"
                                        stroke-width="1.55"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                    >
                                        <path d="M12 20.2a8.2 8.2 0 1 0 0-16.4 8.2 8.2 0 0 0 0 16.4Z"></path>
                                        <path d="M16.65 17.25c1.04-.24 1.98-.82 2.72-1.65-.42 2.02-1.85 3.46-3.92 3.9.63-.57 1.04-1.35 1.2-2.25Z"></path>
                                        <path d="M9.25 11.15h.01M15.1 11.15h.01" stroke-width="2.1"></path>
                                        <path d="M9.4 14.6c1.28 1.1 3.62 1.1 4.9 0" stroke-width="1.45"></path>
                                    </svg>
                                </span>
                                <div class="flora-chat__composer-actions">
                                    <button
                                        id=COMPOSER_VOICE_ID
                                        class="flora-chat__voice-record"
                                        type="button"
                                        hidden=true
                                    >
                                        <svg
                                            class="flora-chat__icon"
                                            viewBox="0 0 24 24"
                                            fill="none"
                                            stroke="currentColor"
                                            stroke-width="1.6"
                                            stroke-linecap="round"
                                            stroke-linejoin="round"
                                            aria-hidden="true"
                                        >
                                            <rect x="9" y="3" width="6" height="11" rx="3"></rect>
                                            <path d="M5 11a7 7 0 0 0 14 0M12 18v3M9 21h6"></path>
                                        </svg>
                                        <span class="flora-chat__sr">{voice_record_control}</span>
                                    </button>
                                    <button id=COMPOSER_SEND_ID class="flora-chat__send" type="submit">
                                        <svg
                                            class="flora-chat__icon"
                                            viewBox="0 0 24 24"
                                            fill="none"
                                            stroke="currentColor"
                                            stroke-width="1.6"
                                            stroke-linecap="round"
                                            stroke-linejoin="round"
                                            aria-hidden="true"
                                        >
                                            <path d="M4 20 20 12 4 4l3 8-3 8Z"></path>
                                            <path d="M7 12h13"></path>
                                        </svg>
                                        <span class="flora-chat__sr">{composer_send}</span>
                                    </button>
                                </div>
                            </div>
                            <div id=VOICE_PANEL_ID class="flora-chat__recorder" hidden=true>
                                <div
                                    id=VOICE_METER_ID
                                    class="flora-chat__wave flora-chat__recorder-wave"
                                    hidden=true
                                    aria-hidden="true"
                                ></div>
                                <p id=VOICE_STATUS_ID class="flora-chat__recorder-status" role="status" aria-live="polite"></p>
                                <div class="flora-chat__recorder-actions">
                                    <button id=VOICE_STOP_ID type="button">{voice_stop_control}</button>
                                    <button id=VOICE_CANCEL_ID type="button">{voice_cancel_control}</button>
                                </div>
                            </div>
                            <input
                                id=COMPOSER_PHOTO_INPUT_ID
                                type="file"
                                accept="image/jpeg,image/png,image/webp"
                                multiple=true
                                hidden=true
                            />
                            <input
                                id=COMPOSER_VIDEO_INPUT_ID
                                type="file"
                                accept="video/mp4,video/quicktime,video/webm"
                                hidden=true
                            />
                            <p id=COMPOSER_ERROR_ID class="flora-chat__error" role="alert" hidden=true></p>
                        </form>
                    </div>
                </section>
            </div>
            <section
                id=UNLOCK_ID
                class="flora-chat__unlock"
                aria-labelledby="flora-chat-unlock-title"
            >
                <div
                    class="flora-chat__unlock-card"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="flora-chat-unlock-title"
                >
                    <div class="flora-chat__unlock-header">
                        <h2 id="flora-chat-unlock-title" class="flora-chat__unlock-title">
                            {unlock_title}
                        </h2>
                    </div>
                    <div class="flora-chat__unlock-body">
                        <p
                            id=UNLOCK_STATUS_ID
                            class="flora-chat__unlock-status"
                            role="status"
                            aria-live="polite"
                        >
                            {unlock_waiting}
                        </p>
                        <form id=UNLOCK_FORM_ID class="flora-chat__unlock-form" hidden=true>
                            <label for=UNLOCK_PASSWORD_ID>{password_label}</label>
                            <input
                                id=UNLOCK_PASSWORD_ID
                                type="password"
                                autocomplete="current-password"
                            />
                            <button id=UNLOCK_SUBMIT_ID type="submit">{unlock_submit}</button>
                        </form>
                        <p id=UNLOCK_ERROR_ID class="flora-chat__error" role="alert" hidden=true></p>
                        <div id=RECOVERY_ID class="flora-chat__recovery" hidden=true>
                            <p id=RECOVERY_STATUS_ID class="flora-chat__recovery-status" role="status" aria-live="polite"></p>
                            <button
                                id=RECOVERY_START_ID
                                type="button"
                                data-recovery-action=RECOVERY_ACTION_START
                            >
                                {recovery_action}
                            </button>
                            <button
                                id=RECOVERY_CHECK_ID
                                type="button"
                                data-recovery-action=RECOVERY_ACTION_CHECK
                                hidden=true
                            >
                                {recovery_check}
                            </button>
                            <p id=RECOVERY_ERROR_ID class="flora-chat__error" role="alert" hidden=true></p>
                        </div>
                    </div>
                </div>
            </section>
            <noscript>
                <p class="flora-chat__empty">{noscript}</p>
            </noscript>
        </main>
    }
    .into_view()
    .to_html()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_resolves_and_keeps_the_shell_origin() {
        for (locale, title) in [
            (Locale::En, "Messages"),
            (Locale::Ru, "Сообщения"),
            (Locale::Ar, "الرسائل"),
        ] {
            let content = MessagingContent::resolve(locale, "https://social.flora-s.net")
                .unwrap_or_else(|error| panic!("{locale:?}: {error}"));
            assert_eq!(content.title, title);
            assert_eq!(content.shell_origin, "https://social.flora-s.net");
            assert!(!content.waiting_label.is_empty());
            assert!(!content.list_empty.is_empty());
            assert!(!content.locked_body.is_empty());
            assert!(!content.sender_me.is_empty());
            assert!(!content.status_online.is_empty());
            assert!(!content.status_offline.is_empty());
            assert!(!content.noscript.is_empty());
        }
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn the_body_carries_the_bridge_contract_and_no_executable_markup() {
        let content =
            MessagingContent::resolve(Locale::En, "https://social.flora-s.net").expect("content");
        let body = body_html(content);
        assert!(body.contains("id=\"flora-main\""));
        assert!(body.contains("data-flora-route=\"messages\""));
        assert!(body.contains("data-flora-shell-origin=\"https://social.flora-s.net\""));
        assert!(body.contains("data-flora-bridge=\"waiting\""));
        assert!(body.contains("data-flora-realtime=\"off\""));
        assert!(body.contains("data-flora-unlock=\"waiting\""));
        assert!(body.contains("data-flora-idle-seconds=\"300\""));
        assert!(body.contains("id=\"flora-bridge-status\""));
        assert!(body.contains("role=\"status\""));
        assert!(body.contains("id=\"flora-bridge-unread\""));
        assert!(body.contains("data-flora-label-connected="));
        assert!(body.contains("data-flora-label-locked-preview="));
        assert!(body.contains("data-flora-label-sender-me="));
        assert!(body.contains("id=\"flora-chat-conversations\""));
        assert!(body.contains("id=\"flora-chat-thread\""));
        assert!(body.contains("class=\"flora-chat__messages\""));
        assert!(body.contains("class=\"flora-chat__sidebar\""));
        assert!(body.contains("class=\"flora-chat__main\""));
        assert!(body.contains("class=\"flora-chat__dock\""));
        assert!(body.contains("class=\"flora-chat__unlock-card\""));
        assert!(body.contains("placeholder=\"Message\""));
        assert!(body.contains("tabindex=\"0\""));
        assert!(body.contains("id=\"flora-chat-list-empty\""));
        assert!(body.contains("id=\"flora-chat-conversations-more\""));
        assert!(body.contains("id=\"flora-chat-thread-more\""));
        assert!(body.contains("id=\"flora-chat-thread-back\""));
        assert!(body.contains("class=\"flora-chat__back\""));
        assert!(body.contains("aria-label=\"Назад к списку чатов\""));
        assert!(body.contains("class=\"flora-chat__more\""));
        assert!(body.contains("data-flora-label-more-conversations="));
        assert!(body.contains("data-flora-label-more-messages="));
        assert!(body.contains("id=\"flora-chat-peer-header\""));
        assert!(body.contains("id=\"flora-chat-peer-avatar\""));
        assert!(body.contains("id=\"flora-chat-peer-name\""));
        assert!(body.contains("id=\"flora-chat-peer-handle\""));
        assert!(body.contains("id=\"flora-chat-peer-status\""));
        assert!(body.contains("data-flora-label-status-online="));
        assert!(body.contains("data-flora-label-status-offline="));
        assert!(body.contains("id=\"flora-chat-error\""));
        assert!(body.contains("id=\"flora-chat-retry\""));
        assert!(body.contains("id=\"flora-chat-labels\""));
        assert!(!body.contains("data-flora-label-unlock-no-keys="));
        assert!(body.contains("id=\"flora-chat-search\""));
        assert!(body.contains("placeholder=\"Поиск чатов и сообщений\""));
        assert!(body.contains("flora-chat__dropdown-text"));
        assert!(body.contains("Последние"));
        assert!(body.contains("От всех"));
        assert!(body.contains("aria-label=\"Создать папку или группу\""));
        assert!(body.contains("data-flora-label-unlock-needs="));
        assert!(body.contains("data-flora-label-unlock-backup-unreadable="));
        assert!(body.contains("data-flora-label-unlock-idle="));
        assert!(body.contains("data-flora-label-composer="));
        assert!(body.contains("id=\"flora-chat-unlock"));
        assert!(body.contains("id=\"flora-chat-unlock-status\""));
        assert!(body.contains("id=\"flora-chat-unlock-form\""));
        assert!(body.contains("End-to-end encryption"));
        assert!(!body.contains("Обновление шифрования сообщений"));
        assert!(!body.contains("id=\"flora-chat-unlock-actions\""));
        assert!(body.contains("id=\"flora-chat-unlock-password\""));
        assert!(body.contains("autocomplete=\"current-password\""));
        assert!(body.contains("id=\"flora-chat-locked\""));
        assert!(body.contains("id=\"flora-chat-composer"));
        assert!(body.contains("id=\"flora-chat-composer-text\""));
        assert!(body.contains("id=\"flora-chat-composer-voice\""));
        assert!(body.contains("id=\"flora-chat-composer-photo\""));
        assert!(body.contains("id=\"flora-chat-composer-photo-input\""));
        assert!(body.contains("accept=\"image/jpeg,image/png,image/webp\""));
        assert!(body.contains("multiple"));
        assert!(body.contains("id=\"flora-chat-photo-stage\""));
        assert!(body.contains("id=\"flora-chat-photo-stage-list\""));
        assert!(body.contains("id=\"flora-chat-photo-stage-send\""));
        assert!(body.contains("id=\"flora-chat-photo-stage-clear\""));
        assert!(body.contains("aria-labelledby=\"flora-chat-photo-stage-title\""));
        assert!(body.contains("id=\"flora-chat-composer-video\""));
        assert!(body.contains("id=\"flora-chat-composer-video-input\""));
        assert!(body.contains("accept=\"video/mp4,video/quicktime,video/webm\""));
        assert!(body.contains("id=\"flora-chat-voice-panel\""));
        assert!(body.contains("id=\"flora-chat-voice-meter\""));
        assert!(body.contains("flora-chat__recorder-wave"));
        assert!(body.contains("id=\"flora-chat-voice-status\""));
        assert!(body.contains("data-flora-label-voice-preview="));
        assert!(body.contains("data-flora-label-voice-recording="));
        assert!(body.contains("data-flora-label-photo-preview="));
        assert!(body.contains("data-flora-label-photo-load="));
        assert!(body.contains("data-flora-label-photo-send="));
        assert!(body.contains("data-flora-label-photo-send-many="));
        assert!(body.contains("data-flora-label-photo-remove="));
        assert!(body.contains("data-flora-label-photo-limit="));
        assert!(body.contains("data-flora-label-photo-load-item="));
        assert!(body.contains("data-flora-label-photo-preview-item="));
        assert!(body.contains("data-flora-label-video-preview="));
        assert!(body.contains("data-flora-label-video-load="));
        assert!(body.contains("id=\"flora-chat-devices\""));
        assert!(body.contains("data-flora-devices=\"off\""));
        assert!(body.contains("id=\"flora-chat-devices-status\""));
        assert!(body.contains("id=\"flora-chat-devices-list\""));
        assert!(body.contains("id=\"flora-chat-devices-refresh\""));
        assert!(body.contains("id=\"flora-chat-devices-convert\""));
        assert!(body.contains("id=\"flora-chat-devices-convert-hint\""));
        assert!(body.contains("data-flora-label-devices-convert="));
        assert!(body.contains("data-flora-label-devices-converting="));
        assert!(body.contains("data-flora-label-devices-convert-hint="));
        assert!(body.contains("data-flora-label-devices-converted="));
        assert!(body.contains("id=\"flora-chat-devices-error\""));
        assert!(body.contains("aria-labelledby=\"flora-chat-devices-title\""));
        assert!(body.contains("data-flora-label-devices-title="));
        assert!(body.contains("data-flora-label-devices-approve="));
        assert!(body.contains("data-flora-label-devices-pending-self="));
        assert!(body.contains("data-flora-label-devices-fingerprint="));
        assert!(body.contains("data-flora-label-devices-confirm-approve="));
        assert!(body.contains("data-flora-label-devices-cancel="));
        assert!(body.contains("data-flora-label-devices-recovery="));
        assert!(body.contains("data-flora-label-devices-recovery-sending="));
        assert!(body.contains("data-flora-label-devices-recovery-confirm="));
        assert!(body.contains("data-flora-label-devices-recovery-sent="));
        assert!(body.contains("data-flora-label-devices-recovery-error="));
        assert!(body.contains("id=\"flora-chat-recovery\""));
        assert!(body.contains("id=\"flora-chat-recovery-status\""));
        assert!(body.contains("id=\"flora-chat-recovery-error\""));
        assert!(body.contains("id=\"flora-chat-recovery-start\""));
        assert!(body.contains("data-recovery-action=\"start\""));
        assert!(body.contains("data-recovery-action=\"check\""));
        assert!(body.contains("id=\"flora-chat-recovery-labels\""));
        assert!(body.contains("data-flora-label-recovery-action="));
        assert!(body.contains("data-flora-label-recovery-waiting="));
        assert!(body.contains("data-flora-label-recovery-approved="));
        assert!(body.contains("data-flora-label-recovery-finish="));
        assert!(body.contains("data-flora-label-recovery-device-name="));
        assert!(body.contains("type=\"password\""));
        assert!(body.contains("<noscript>"));
        assert!(!body.contains("data-flora-payload"));
        assert!(!body.contains("<script"));
        assert!(!body.contains("<style"));
        assert!(!body.contains(" style=\""));
        assert!(!body.contains("<!--"));
    }

    #[cfg(feature = "leptos-ssr")]
    #[test]
    fn the_shell_origin_is_escaped() {
        let content =
            MessagingContent::resolve(Locale::En, "https://x.test/\"onload=\"a").expect("content");
        let body = body_html(content);
        assert!(!body.contains("\"onload=\""));
        assert!(body.contains("&quot;onload=&quot;"));
    }
}
