#![forbid(unsafe_code)]
// The v2 chat profile relies on the key backup restore; the v1 trusted-device
// recovery stays as the SSR contract surface until the v2 flow replaces it.
#![allow(dead_code)]
// Listener and timer slots hold `Closure` keep-alives by design, exactly like
// `web_chat` and `chat_devices`.
#![allow(clippy::type_complexity)]
//! Target-side trusted-device recovery (`P6-2y`).
//!
//! A browser that lost its E2E material after a password reset cannot open the
//! account's password backup: the ciphertext is still wrapped with the previous
//! password. This module owns the product surface of the documented flow
//! (`documents/security/e2e_security.md` §Devices, §Unlock-complete):
//!
//! 1. The unlock panel offers **Recover this browser** when the resolve proves
//!    the backup exists but cannot be opened (or the account FSM is `recovering`).
//! 2. The start action reads the backup metadata, enrolls a fresh device
//!    identity as `pending` in the `primaryKeyEpochId` epoch and persists the
//!    pending profile, so a reload resumes the wait instead of losing it.
//! 3. The panel shows the signing-key fingerprint of this browser and polls the
//!    registry (plus a manual check button) until a trusted device approves it.
//! 4. Once the row is `Active`, the password form returns and its submit runs
//!    `unlock-complete` through the kernel; the adopted material replaces the
//!    pending profile and the chat unlocks.
//!
//! # Boundaries
//!
//! The module signs nothing and parses no envelope: enrollment, polling and the
//! recovery completion all live in the I/O-free `flora-client-fscp` kernel, and
//! this file owns only the DOM state, the network adapter and the localized
//! strings. The bridge token is read from the live session per request; the
//! pending material is dropped on lock, logout and successful recovery.
//!
//! # Security
//!
//! - The pending identity publishes nothing into `user_e2e_keys` and carries no
//!   rights until an active device signs the approve.
//! - The profile write holds the cross-tab owner gate, the same one the resolve
//!   holds, so a queued resolve never interleaves the pending write.
//! - Every async completion is guarded by a generation counter: a late response
//!   from a closed or replaced flow never repaints the next one.
//! - A rejected or missing registry row stops the poll and offers a fresh
//!   enrollment; the panel never pretends the approve happened.

use std::cell::{Cell, RefCell};

use flora_client_web::fscp_profile::{
    E2eApi, FscpLocalMaterial, FscpPendingEnrollment, FscpRecoveryError, OwnerSerializer,
    TransportError, adopt_recovered_material, begin_pending_enrollment, complete_pending_recovery,
    device_signing_public_key_base64_url, pending_enrollment_state, persist_fscp_local_material,
};
use flora_client_web::web::{WebFscpKeyStorage, WebLocksExecutor, WebRng};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Document, Element, Event};

use social_web_view::messaging as view;

use crate::chat::{
    PendingEnrollmentDecision, device_fingerprint, fill_placeholders, pending_enrollment_decision,
    recovery_completion_failure,
};
use crate::chat_api::{BridgeE2eApi, JsonHttp};
use crate::web_chat::{
    BridgeSnapshot, bridge_snapshot, config_attr, messaging_profile_id, request, set_unlock_state,
};

/// Delay between two registry polls of the pending row, milliseconds.
const POLL_MS: i32 = 5_000;

thread_local! {
    /// What the recovery block paints now.
    static PANEL: RefCell<Panel> = const { RefCell::new(Panel::new()) };
    /// Bumped on every start, resume and clear; a late response for an older
    /// generation never repaints.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    /// One enrollment request at a time.
    static STARTING: Cell<bool> = const { Cell::new(false) };
    /// One recovery completion at a time.
    static FINISHING: Cell<bool> = const { Cell::new(false) };
    /// One registry poll at a time.
    static POLLING: Cell<bool> = const { Cell::new(false) };
    /// Pending registry poll handle.
    static POLL: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Poll closure kept alive while its timer runs.
    static POLL_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Delegated action listener of the recovery block.
    static ACTIONS: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
}

/// Which step the recovery block shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// The block is hidden.
    Hidden,
    /// The account can start a recovery.
    Offer,
    /// A pending row waits for a trusted device.
    Waiting,
    /// The row is active; the password finishes the recovery.
    Approved,
}

/// What the block knows and shows.
struct Panel {
    screen: Screen,
    /// Pending identity the wait and the completion use; dropped with the panel.
    pending: Option<FscpLocalMaterial>,
    /// Failure line of the start step.
    error: Option<String>,
}

impl Panel {
    const fn new() -> Self {
        Self {
            screen: Screen::Hidden,
            pending: None,
            error: None,
        }
    }

    fn screen() -> Screen {
        PANEL.with(|slot| slot.borrow().screen)
    }

    /// Short-lived duplicate of the pending identity for one request; the panel
    /// keeps the only long-lived copy.
    fn pending_duplicate() -> Option<FscpLocalMaterial> {
        PANEL.with(|slot| {
            slot.borrow().pending.as_ref().map(|material| {
                material.with_device_uuid_from_server(
                    material.device_uuid_from_server().map(str::to_owned),
                )
            })
        })
    }
}

/// Action dispatched by the delegated block listener.
#[derive(Clone, Copy)]
enum Action {
    Start,
    Check,
}

/// Bridge-authorized JSON transport for the recovery routes.
struct Http {
    token: String,
}

impl JsonHttp for Http {
    async fn send<'a>(
        &'a self,
        method: &'a str,
        url: &'a str,
        body: Option<&'a str>,
    ) -> Result<(u16, String), ()> {
        request(method, url, &self.token, body).await
    }
}

/// Installs the block listener once per document.
pub(crate) fn install(document: &Document) {
    let Some(block) = document.get_element_by_id(view::RECOVERY_ID) else {
        return;
    };
    let document = document.clone();
    let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some(target) = event.target() else {
            return;
        };
        let Ok(target) = target.dyn_into::<Element>() else {
            return;
        };
        let Ok(Some(button)) = target.closest("[data-recovery-action]") else {
            return;
        };
        let Some(action) = button.get_attribute(view::RECOVERY_ACTION_ATTR) else {
            return;
        };
        let action = match action.as_str() {
            view::RECOVERY_ACTION_START => Action::Start,
            view::RECOVERY_ACTION_CHECK => Action::Check,
            _ => return,
        };
        match action {
            Action::Start => start(document.clone()),
            Action::Check => request_check(document.clone()),
        }
    });
    let _ = block.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
    ACTIONS.with(|slot| *slot.borrow_mut() = Some(closure));
}

/// Offers the recovery action next to the password form.
///
/// `recovering` marks the server FSM `recovering`: the old backup can never open
/// with the new password, so the panel shows the recovery status instead of the
/// password form and this module owns that phase.
pub(crate) fn offer(document: &Document, recovering: bool) {
    if STARTING.get() || FINISHING.get() {
        return;
    }
    if !matches!(Panel::screen(), Screen::Hidden | Screen::Offer) {
        return;
    }
    let labels = labels(document);
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.screen = Screen::Offer;
        panel.pending = None;
        panel.error = None;
    });
    if recovering {
        set_unlock_state(
            document,
            view::UNLOCK_RECOVERING,
            &labels.recovering,
            false,
            None,
            false,
        );
    }
    set_submit_label(
        document,
        &config_attr(document, view::LABEL_UNLOCK_SUBMIT_ATTR),
    );
    paint_offer(document, &labels, None);
}

/// Resumes the wait from a profile the resolve reported as `registration_pending`.
pub(crate) fn resume(document: &Document, material: FscpLocalMaterial) {
    // A renewal resolve also reports `registration_pending`; it must not
    // interrupt the completion that is already rewriting the profile, and it
    // must not send an approved browser back to the wait.
    if FINISHING.get() {
        return;
    }
    let approved_same = PANEL.with(|slot| {
        let panel = slot.borrow();
        panel.screen == Screen::Approved
            && panel
                .pending
                .as_ref()
                .and_then(FscpLocalMaterial::device_uuid_from_server)
                == material.device_uuid_from_server()
    });
    if approved_same {
        return;
    }
    let labels = labels(document);
    let status = waiting_status(&labels, &material);
    bump_generation();
    stop_poll();
    STARTING.set(false);
    FINISHING.set(false);
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.screen = Screen::Waiting;
        panel.pending = Some(material);
        panel.error = None;
    });
    set_unlock_state(document, view::UNLOCK_PENDING, "", false, None, false);
    set_submit_label(
        document,
        &config_attr(document, view::LABEL_UNLOCK_SUBMIT_ATTR),
    );
    paint_waiting(document, &labels, &status);
    schedule_poll(document);
}

/// Consumes the unlock-form submit while the recovery owns the form.
///
/// Returns `true` when the submit belongs to the finish step (or was refused for
/// an empty password), so the caller never falls through to a password restore.
pub(crate) fn submit_password(document: &Document, password: Option<&str>) -> bool {
    if Panel::screen() != Screen::Approved {
        return false;
    }
    let labels = labels(document);
    let Some(password) = password.map(str::trim).filter(|value| !value.is_empty()) else {
        finish_error(document, &labels, &labels.no_password);
        return true;
    };
    let Some(snapshot) = bridge_snapshot() else {
        finish_error(document, &labels, &labels.complete_error);
        return true;
    };
    let Some(pending) = Panel::pending_duplicate() else {
        finish_error(document, &labels, &labels.complete_error);
        return true;
    };
    if FINISHING.replace(true) {
        return true;
    }
    let generation = GENERATION.with(Cell::get);
    let profile_id = messaging_profile_id(&snapshot.origin);
    set_unlock_state(
        document,
        view::UNLOCK_RECOVERY,
        &labels.finishing,
        false,
        None,
        false,
    );
    hide_block(document);
    let document = document.clone();
    let password = password.to_string();
    spawn_local(async move {
        let outcome = finish_recovery(&snapshot, &profile_id, &pending, &password).await;
        if !current(generation) {
            return;
        }
        FINISHING.set(false);
        match outcome {
            Ok(material) => crate::web_chat::open_recovered_material(&document, material),
            Err(error) => {
                let text = match recovery_completion_failure(&error) {
                    crate::chat::RecoveryCompletionFailure::NoPassword => {
                        labels.no_password.clone()
                    }
                    crate::chat::RecoveryCompletionFailure::KeyMissing => {
                        labels.key_missing.clone()
                    }
                    crate::chat::RecoveryCompletionFailure::KeyRejected => {
                        labels.key_rejected.clone()
                    }
                    crate::chat::RecoveryCompletionFailure::Other => labels.complete_error.clone(),
                };
                PANEL.with(|slot| slot.borrow_mut().error = Some(text.clone()));
                finish_error(&document, &labels, &text);
            }
        }
    });
    true
}

/// Drops the block, the pending identity and the poll; called on lock, logout and
/// once the keys are open.
pub(crate) fn clear(document: &Document) {
    bump_generation();
    stop_poll();
    STARTING.set(false);
    FINISHING.set(false);
    POLLING.set(false);
    PANEL.with(|slot| *slot.borrow_mut() = Panel::new());
    hide_block(document);
    set_submit_label(
        document,
        &config_attr(document, view::LABEL_UNLOCK_SUBMIT_ATTR),
    );
}

fn current(generation: u64) -> bool {
    GENERATION.with(Cell::get) == generation
}

fn bump_generation() -> u64 {
    GENERATION.with(|value| {
        value.update(|generation| generation.wrapping_add(1));
        value.get()
    })
}

/// Starts the pending enrollment (or retries its profile write after a failure).
fn start(document: Document) {
    if Panel::screen() != Screen::Offer || STARTING.replace(true) {
        return;
    }
    let labels = labels(&document);
    let generation = GENERATION.with(Cell::get);
    PANEL.with(|slot| slot.borrow_mut().error = None);
    set_block_status(&document, &labels.starting);
    set_error(&document, None);
    show_action(&document, view::RECOVERY_START_ID, false);
    show_action(&document, view::RECOVERY_CHECK_ID, false);
    let Some(snapshot) = bridge_snapshot() else {
        STARTING.set(false);
        failed(document, &labels, &labels.error);
        return;
    };
    let profile_id = messaging_profile_id(&snapshot.origin);
    let existing = Panel::pending_duplicate();
    let document = document.clone();
    spawn_local(async move {
        let outcome = begin_recovery(&snapshot, &profile_id, &labels.device_name, existing).await;
        if !current(generation) {
            return;
        }
        STARTING.set(false);
        match outcome {
            Ok(material) => show_waiting(&document, &labels, material),
            Err(BeginFailure::NoBackup) => failed(document, &labels, &labels.no_backup),
            Err(BeginFailure::Other) => failed(document, &labels, &labels.error),
        }
    });
}

fn failed(document: Document, labels: &Labels, text: &str) {
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.screen = Screen::Offer;
        panel.error = Some(text.to_owned());
    });
    paint_offer(&document, labels, Some(text));
}

fn show_waiting(document: &Document, labels: &Labels, material: FscpLocalMaterial) {
    let status = waiting_status(labels, &material);
    bump_generation();
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.screen = Screen::Waiting;
        panel.pending = Some(material);
        panel.error = None;
    });
    set_unlock_state(document, view::UNLOCK_PENDING, "", false, None, false);
    paint_waiting(document, labels, &status);
    schedule_poll(document);
}

/// Switches the panel to the finish step once the registry row is `Active`.
fn show_approved(document: &Document) {
    if Panel::screen() != Screen::Waiting {
        return;
    }
    let labels = labels(document);
    stop_poll();
    POLLING.set(false);
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.screen = Screen::Approved;
        panel.error = None;
    });
    hide_block(document);
    set_unlock_state(
        document,
        view::UNLOCK_RECOVERY,
        &labels.approved,
        true,
        None,
        false,
    );
    set_submit_label(document, &labels.finish);
}

/// Paints one failed finish without dropping the pending identity.
fn finish_error(document: &Document, labels: &Labels, text: &str) {
    set_submit_label(document, &labels.finish);
    set_unlock_state(
        document,
        view::UNLOCK_RECOVERY,
        &labels.approved,
        true,
        Some(text),
        false,
    );
}

/// A row that disappeared or was revoked: offer a fresh enrollment.
fn show_rejected(document: &Document) {
    if Panel::screen() != Screen::Waiting {
        return;
    }
    let labels = labels(document);
    stop_poll();
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.screen = Screen::Offer;
        panel.pending = None;
        panel.error = Some(labels.rejected.clone());
    });
    set_unlock_state(document, view::UNLOCK_NEEDS_PASSWORD, "", true, None, false);
    set_submit_label(
        document,
        &config_attr(document, view::LABEL_UNLOCK_SUBMIT_ATTR),
    );
    paint_offer(document, &labels, Some(&labels.rejected));
}

/// Manual check from the waiting panel: one poll now, the timer stays armed.
fn request_check(document: Document) {
    if Panel::screen() != Screen::Waiting {
        return;
    }
    poll_once(document);
}

fn schedule_poll(document: &Document) {
    stop_poll();
    let Some(window) = web_sys::window() else {
        return;
    };
    let document = document.clone();
    let callback = Closure::<dyn FnMut()>::new(move || {
        if Panel::screen() != Screen::Waiting {
            return;
        }
        poll_once(document.clone());
    });
    if let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        POLL_MS,
    ) {
        POLL.with(|slot| *slot.borrow_mut() = Some(handle));
        POLL_CALLBACK.with(|slot| *slot.borrow_mut() = Some(callback));
    }
}

fn stop_poll() {
    if let Some(window) = web_sys::window()
        && let Some(handle) = POLL.with(|slot| slot.borrow_mut().take())
    {
        window.clear_timeout_with_handle(handle);
    }
    POLL_CALLBACK.with(|slot| *slot.borrow_mut() = None);
}

fn poll_once(document: Document) {
    if Panel::screen() != Screen::Waiting || POLLING.replace(true) {
        return;
    }
    let generation = GENERATION.with(Cell::get);
    let Some(material) = Panel::pending_duplicate() else {
        POLLING.set(false);
        return;
    };
    let Some(snapshot) = bridge_snapshot() else {
        POLLING.set(false);
        return;
    };
    spawn_local(async move {
        let outcome = {
            let http = Http {
                token: snapshot.token.clone(),
            };
            let api = BridgeE2eApi::new(&http, &snapshot.origin);
            pending_enrollment_state(&api, &material).await
        };
        POLLING.set(false);
        if !current(generation) || Panel::screen() != Screen::Waiting {
            return;
        }
        match outcome {
            Ok(state) => match pending_enrollment_decision(&state) {
                PendingEnrollmentDecision::Approved => show_approved(&document),
                PendingEnrollmentDecision::Waiting => schedule_poll(&document),
                PendingEnrollmentDecision::Rejected => show_rejected(&document),
            },
            // A poll failure keeps the wait: the next tick retries, and the manual
            // check lets the user force one.
            Err(_) => schedule_poll(&document),
        }
    });
}

/// Why the pending enrollment could not start.
enum BeginFailure {
    /// The account publishes no backup metadata to enroll into.
    NoBackup,
    /// Anything else (network, registration refused, profile write).
    Other,
}

/// Reads the backup metadata, enrolls the pending identity and persists it.
async fn begin_recovery(
    snapshot: &BridgeSnapshot,
    profile_id: &str,
    device_name: &str,
    existing: Option<FscpLocalMaterial>,
) -> Result<FscpLocalMaterial, BeginFailure> {
    let material = match existing {
        Some(material) => material,
        None => {
            let http = Http {
                token: snapshot.token.clone(),
            };
            let api = BridgeE2eApi::new(&http, &snapshot.origin);
            let metadata = api.get_key_backup().await.map_err(|error| match error {
                TransportError::Status { status: 404 } => BeginFailure::NoBackup,
                _ => BeginFailure::Other,
            })?;
            let mut rng = WebRng;
            let enrollment = begin_pending_enrollment(&api, &metadata, device_name, &mut rng)
                .await
                .map_err(|error| match error {
                    FscpRecoveryError::MissingPrimaryEpoch => BeginFailure::NoBackup,
                    _ => BeginFailure::Other,
                })?;
            enrollment.material
        }
    };
    persist_profile(snapshot, profile_id, &material)
        .await
        .map_err(|()| BeginFailure::Other)?;
    Ok(material)
}

/// Runs the target-side completion and composes the usable profile.
async fn finish_recovery(
    snapshot: &BridgeSnapshot,
    profile_id: &str,
    material: &FscpLocalMaterial,
    password: &str,
) -> Result<FscpLocalMaterial, FscpRecoveryError> {
    let epoch = material
        .pending_device_epoch()
        .ok_or(FscpRecoveryError::Protocol)?
        .to_owned();
    let device_uuid = material
        .device_uuid_from_server()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(FscpRecoveryError::NotRegistered)?
        .to_ascii_lowercase();
    let pending = FscpPendingEnrollment {
        key_epoch_id: epoch,
        device_uuid,
        material: material
            .with_device_uuid_from_server(material.device_uuid_from_server().map(str::to_owned)),
    };
    let http = Http {
        token: snapshot.token.clone(),
    };
    let api = BridgeE2eApi::new(&http, &snapshot.origin);
    let mut rng = WebRng;
    let completed =
        complete_pending_recovery(&api, &snapshot.owner, &pending, password, &mut rng).await?;
    let adopted = adopt_recovered_material(completed, &pending.material)?;
    persist_profile(snapshot, profile_id, &adopted)
        .await
        .map_err(|()| FscpRecoveryError::Protocol)?;
    Ok(adopted)
}

/// Writes the profile under the cross-tab owner gate the resolve holds.
async fn persist_profile(
    snapshot: &BridgeSnapshot,
    profile_id: &str,
    material: &FscpLocalMaterial,
) -> Result<(), ()> {
    let owner = snapshot.owner.clone();
    let storage_owner = owner.clone();
    let profile_id = profile_id.to_string();
    let material = material
        .with_device_uuid_from_server(material.device_uuid_from_server().map(str::to_owned));
    WebLocksExecutor
        .run(&owner, move || async move {
            let mut storage = WebFscpKeyStorage::open(&profile_id).await.map_err(|_| ())?;
            persist_fscp_local_material(&mut storage, &storage_owner, &material)
                .await
                .map_err(|_| ())
        })
        .await
}

struct Labels {
    action: String,
    hint: String,
    starting: String,
    waiting: String,
    check: String,
    approved: String,
    finish: String,
    finishing: String,
    no_backup: String,
    rejected: String,
    key_missing: String,
    key_rejected: String,
    no_password: String,
    error: String,
    complete_error: String,
    recovering: String,
    device_name: String,
}

fn labels(document: &Document) -> Labels {
    Labels {
        action: config_attr(document, view::LABEL_RECOVERY_ACTION_ATTR),
        hint: config_attr(document, view::LABEL_RECOVERY_HINT_ATTR),
        starting: config_attr(document, view::LABEL_RECOVERY_STARTING_ATTR),
        waiting: config_attr(document, view::LABEL_RECOVERY_WAITING_ATTR),
        check: config_attr(document, view::LABEL_RECOVERY_CHECK_ATTR),
        approved: config_attr(document, view::LABEL_RECOVERY_APPROVED_ATTR),
        finish: config_attr(document, view::LABEL_RECOVERY_FINISH_ATTR),
        finishing: config_attr(document, view::LABEL_RECOVERY_FINISHING_ATTR),
        no_backup: config_attr(document, view::LABEL_RECOVERY_NO_BACKUP_ATTR),
        rejected: config_attr(document, view::LABEL_RECOVERY_REJECTED_ATTR),
        key_missing: config_attr(document, view::LABEL_RECOVERY_KEY_MISSING_ATTR),
        key_rejected: config_attr(document, view::LABEL_RECOVERY_KEY_REJECTED_ATTR),
        no_password: config_attr(document, view::LABEL_RECOVERY_NO_PASSWORD_ATTR),
        error: config_attr(document, view::LABEL_RECOVERY_ERROR_ATTR),
        complete_error: config_attr(document, view::LABEL_RECOVERY_COMPLETE_ERROR_ATTR),
        recovering: config_attr(document, view::LABEL_RECOVERY_RECOVERING_ATTR),
        device_name: config_attr(document, view::LABEL_RECOVERY_DEVICE_NAME_ATTR),
    }
}

fn waiting_status(labels: &Labels, material: &FscpLocalMaterial) -> String {
    let signing = device_signing_public_key_base64_url(material).unwrap_or_default();
    fill_placeholders(
        &labels.waiting,
        &[("fingerprint", &device_fingerprint(&signing))],
    )
}

fn paint_offer(document: &Document, labels: &Labels, error: Option<&str>) {
    set_block_visible(document, true);
    set_block_status(document, &labels.hint);
    set_error(document, error);
    if let Some(button) = document.get_element_by_id(view::RECOVERY_START_ID) {
        let node: &web_sys::Node = button.as_ref();
        node.set_text_content(Some(&labels.action));
    }
    show_action(document, view::RECOVERY_START_ID, true);
    show_action(document, view::RECOVERY_CHECK_ID, false);
}

fn paint_waiting(document: &Document, labels: &Labels, status: &str) {
    set_block_visible(document, true);
    set_block_status(document, status);
    set_error(document, None);
    if let Some(button) = document.get_element_by_id(view::RECOVERY_CHECK_ID) {
        let node: &web_sys::Node = button.as_ref();
        node.set_text_content(Some(&labels.check));
    }
    show_action(document, view::RECOVERY_START_ID, false);
    show_action(document, view::RECOVERY_CHECK_ID, true);
}

fn hide_block(document: &Document) {
    set_block_visible(document, false);
    set_block_status(document, "");
    set_error(document, None);
    show_action(document, view::RECOVERY_START_ID, false);
    show_action(document, view::RECOVERY_CHECK_ID, false);
}

fn set_block_visible(document: &Document, visible: bool) {
    if let Some(block) = document.get_element_by_id(view::RECOVERY_ID) {
        toggle_element_hidden(&block, !visible);
    }
}

fn set_block_status(document: &Document, text: &str) {
    set_text(document, view::RECOVERY_STATUS_ID, text);
}

fn set_error(document: &Document, text: Option<&str>) {
    toggle_hidden(document, view::RECOVERY_ERROR_ID, text.is_none());
    set_text(document, view::RECOVERY_ERROR_ID, text.unwrap_or_default());
}

fn show_action(document: &Document, id: &str, visible: bool) {
    if let Some(button) = document.get_element_by_id(id) {
        toggle_element_hidden(&button, !visible);
    }
}

fn set_submit_label(document: &Document, label: &str) {
    set_text(document, view::UNLOCK_SUBMIT_ID, label);
}

fn toggle_hidden(document: &Document, id: &str, hidden: bool) {
    if let Some(element) = document.get_element_by_id(id) {
        toggle_element_hidden(&element, hidden);
    }
}

fn toggle_element_hidden(element: &Element, hidden: bool) {
    if hidden {
        let _ = element.set_attribute("hidden", "");
    } else {
        let _ = element.remove_attribute("hidden");
    }
}

fn set_text(document: &Document, id: &str, text: &str) {
    if let Some(element) = document.get_element_by_id(id) {
        let node: &web_sys::Node = element.as_ref();
        node.set_text_content(Some(text));
    }
}
