#![forbid(unsafe_code)]
// The v2 chat profile opens its own device; the v1 registry panel stays as the
// SSR contract surface until the v2 panel replaces it.
#![allow(dead_code)]
// Listener slots hold `Closure<dyn FnMut(…)>` keep-alives by design, exactly like `web_chat`.
#![allow(clippy::type_complexity)]
//! Trusted-device registry panel of the `chat` route group (`P6-2u`/`P6-2w`).
//!
//! The panel reads the account's key-epoch device registry through the shell
//! bridge and lets an active device approve a pending one. Approve and recovery
//! delivery both go through a confirmation step that shows the signing-key
//! fingerprint, so a click can never trust an unnamed key. It never signs
//! anything itself: registration, migration, the approve signature and the D2D
//! recovery envelope all live in the I/O-free `flora-client-fscp` kernel, and
//! this module only owns the DOM state, the network adapter and the localized
//! strings.
//!
//! # Lifecycle
//!
//! The panel is bound to an open FSCP profile: [`after_unlock`] registers the
//! device (migrating the legacy binding on the first shell login), [`refresh`]
//! re-reads the list and [`clear`] hides the panel when the keys close. Every
//! async completion is guarded by a generation counter, so a late response from
//! a closed profile never repaints the next one.
//!
//! # Security
//!
//! - The bridge token is read from the live session on every request; the panel
//!   never stores it.
//! - The approve action asks the chat surface for a short-lived duplicate of the
//!   open material and drops it when the request finishes; the panel keeps no
//!   long-lived copy of the keys.
//! - The approval token returned by `approve` is short-lived: it is kept only to
//!   relay with the recovery envelope and is dropped with the panel on lock/idle.
//! - Only a `Pending` row can be approved, and only while this device is
//!   `Active`; the kernel additionally refuses to approve without a stored
//!   server device id.
//!
//! # Per-browser identity (`P6-2z`)
//!
//! A legacy profile shares the account's original device binding with every other
//! browser, so the registry cannot revoke one browser without the others. While the
//! open material carries no device keypair and its row is `Active`, the panel offers
//! [`convert_legacy_device_identity`]: the kernel registers a fresh device keypair,
//! approves it with the epoch key this browser holds and persists the result under
//! the same cross-tab gate. The action is explicit and repeatable after a failure;
//! nothing is written before the click.

use std::cell::{Cell, RefCell};

use flora_client_web::fscp_profile::{
    BOOTSTRAP_KEY_EPOCH_ID, DeliverRecoveryParams, FscpDeviceConversion, FscpDeviceEnrollment,
    FscpDeviceEntry, FscpDeviceError, FscpDeviceStatus, FscpEnrollmentState, FscpLocalMaterial,
    FscpRecoveryDelivery, FscpRecoveryError, OwnerSerializer, approve_pending_device,
    convert_legacy_device_identity, deliver_recovery_envelope, ensure_registered_device,
    list_devices, persist_fscp_local_material, recovery_payload_from_local_material,
};
use flora_client_web::web::{WebFscpKeyStorage, WebLocksExecutor, WebRng};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Document, Element, Event};

use social_web_view::messaging as view;

use crate::chat::{device_fingerprint, fill_placeholders};
use crate::chat_api::{BridgeE2eApi, JsonHttp};
use crate::web_chat::{
    BridgeSnapshot, bridge_snapshot, config_attr, device_panel_can_approve, device_panel_material,
    format_time, messaging_profile_id, replace_open_material, request,
};

thread_local! {
    /// What the panel paints now.
    static PANEL: RefCell<Panel> = const { RefCell::new(Panel::new()) };
    /// One registry request at a time.
    static INFLIGHT: Cell<bool> = const { Cell::new(false) };
    /// The pending device an approve request is running for.
    static APPROVING: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The active device a recovery-envelope delivery is running for.
    static RECOVERING: RefCell<Option<String>> = const { RefCell::new(None) };
    /// A device-identity conversion is running.
    static CONVERTING: Cell<bool> = const { Cell::new(false) };
    /// Bumped on every unlock and every clear; a late response for an older
    /// generation never repaints.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Delegated approve listener of the device list.
    static LIST_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Reload listener of the panel.
    static REFRESH_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Listener of the per-browser identity control.
    static CONVERT_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
}

/// What the panel knows and shows.
struct Panel {
    visible: bool,
    enrollment: Option<FscpEnrollmentState>,
    current: Option<String>,
    entries: Vec<FscpDeviceEntry>,
    error: Option<String>,
    notice: Option<String>,
    /// Pending row whose approve confirmation is open.
    confirm_approve: Option<String>,
    /// Active row whose recovery-delivery confirmation is open.
    confirm_recovery: Option<String>,
    /// Short-lived approval token the last approve returned; the recovery relay sends
    /// it with the envelope so the target can finish `unlock-complete`.
    approval_token: Option<String>,
    /// Device the stored approval token was issued for; the relay sends it only to that row.
    approval_token_device: Option<String>,
    /// This browser still shares the account's original device binding.
    can_convert: bool,
}

impl Panel {
    const fn new() -> Self {
        Self {
            visible: false,
            enrollment: None,
            current: None,
            entries: Vec::new(),
            error: None,
            notice: None,
            confirm_approve: None,
            confirm_recovery: None,
            approval_token: None,
            approval_token_device: None,
            can_convert: false,
        }
    }

    fn reset() -> Self {
        Self::new()
    }

    fn phase(&self) -> &'static str {
        if !self.visible {
            return view::DEVICE_OFF;
        }
        if INFLIGHT.with(Cell::get) {
            return view::DEVICE_ENROLLING;
        }
        match self.enrollment {
            Some(FscpEnrollmentState::Active) => view::DEVICE_ACTIVE,
            Some(FscpEnrollmentState::Pending) => view::DEVICE_PENDING_SELF,
            Some(FscpEnrollmentState::Revoked) => view::DEVICE_REVOKED,
            Some(FscpEnrollmentState::Foreign) => view::DEVICE_FOREIGN,
            _ => view::DEVICE_UNAVAILABLE,
        }
    }
}

/// Row action dispatched by the delegated list listener.
#[derive(Clone, Copy)]
enum Action {
    RequestApprove,
    ConfirmApprove,
    RequestRecovery,
    ConfirmRecovery,
    Cancel,
}

/// Bridge-authorized JSON transport for the device routes.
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

/// Installs the panel listeners once per document.
pub(crate) fn install(document: &Document) {
    if let Some(list) = document.get_element_by_id(view::DEVICES_LIST_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event.target() else {
                return;
            };
            let Ok(target) = target.dyn_into::<Element>() else {
                return;
            };
            for (attribute, action) in [
                ("data-device-approve-confirm", Action::ConfirmApprove),
                ("data-device-recovery-confirm", Action::ConfirmRecovery),
                ("data-device-approve", Action::RequestApprove),
                ("data-device-recovery", Action::RequestRecovery),
                ("data-device-cancel", Action::Cancel),
            ] {
                let Ok(Some(button)) = target.closest(&format!("[{attribute}]")) else {
                    continue;
                };
                let Some(device_uuid) = button.get_attribute(attribute) else {
                    return;
                };
                match action {
                    Action::RequestApprove => request_approve(document.clone(), device_uuid),
                    Action::ConfirmApprove => confirm_approve(document.clone(), device_uuid),
                    Action::RequestRecovery => request_recovery(document.clone(), device_uuid),
                    Action::ConfirmRecovery => confirm_recovery(document.clone(), device_uuid),
                    Action::Cancel => cancel_confirm(document.clone(), device_uuid),
                }
                return;
            }
        });
        let _ = list.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        LIST_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(button) = document.get_element_by_id(view::DEVICES_REFRESH_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
            request_refresh(document.clone());
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        REFRESH_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(button) = document.get_element_by_id(view::DEVICES_CONVERT_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
            request_convert(document.clone());
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        CONVERT_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
}

/// Registers this device in the epoch (legacy migration on first login) and
/// paints the registry. Called after the FSCP profile opened.
pub(crate) fn after_unlock(document: &Document, material: &FscpLocalMaterial) {
    // A renewal re-resolves the same profile; the registry does not change on its own, so an
    // already registered device only needs the manual refresh, not one read per renewal.
    let already_active = PANEL.with(|slot| {
        let panel = slot.borrow();
        matches!(panel.enrollment, Some(FscpEnrollmentState::Active)) && panel.current.is_some()
    });
    if already_active {
        return;
    }
    let Some(snapshot) = bridge_snapshot() else {
        set_unavailable(document);
        return;
    };
    if INFLIGHT.replace(true) {
        return;
    }
    let generation = GENERATION.with(|value| {
        value.update(|generation| generation.wrapping_add(1));
        value.get()
    });
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.visible = true;
        panel.error = None;
        panel.notice = None;
    });
    let material = duplicate(material);
    let legacy = material.device_keys().is_none() && material.pending_device_epoch().is_none();
    let document = document.clone();
    render(&document);
    spawn_local(async move {
        let epoch = BOOTSTRAP_KEY_EPOCH_ID.to_string();
        let outcome = {
            let http = Http {
                token: snapshot.token.clone(),
            };
            let api = BridgeE2eApi::new(&http, &snapshot.origin);
            ensure_registered_device(&api, &material, &epoch, "").await
        };
        if !current(generation) {
            return;
        }
        INFLIGHT.set(false);
        apply_enrollment(&document, outcome, legacy);
    });
}

/// Drops the panel state and hides it; called when the keys close.
pub(crate) fn clear(document: &Document) {
    GENERATION.with(|value| value.update(|generation| generation.wrapping_add(1)));
    INFLIGHT.set(false);
    CONVERTING.set(false);
    APPROVING.with(|slot| *slot.borrow_mut() = None);
    RECOVERING.with(|slot| *slot.borrow_mut() = None);
    PANEL.with(|slot| *slot.borrow_mut() = Panel::reset());
    render(document);
}

fn current(generation: u64) -> bool {
    GENERATION.with(Cell::get) == generation
}

fn apply_enrollment(
    document: &Document,
    outcome: Result<FscpDeviceEnrollment, FscpDeviceError>,
    legacy: bool,
) {
    match outcome {
        Ok(enrollment) => {
            let convertible = legacy && matches!(enrollment.state, FscpEnrollmentState::Active);
            PANEL.with(|slot| {
                let mut panel = slot.borrow_mut();
                panel.visible = true;
                panel.enrollment = Some(enrollment.state.clone());
                panel.current = enrollment.device_uuid;
                panel.entries = enrollment.devices;
                panel.can_convert = convertible;
                panel.error = None;
                panel.notice = None;
            });
        }
        Err(_) => set_unavailable(document),
    }
    render(document);
}

fn set_unavailable(document: &Document) {
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.visible = true;
        panel.enrollment = None;
        panel.entries.clear();
        panel.error = Some(labels().devices_error);
        panel.notice = None;
    });
    render(document);
}

fn request_refresh(document: Document) {
    let Some(snapshot) = bridge_snapshot() else {
        set_unavailable(&document);
        return;
    };
    if INFLIGHT.replace(true) {
        return;
    }
    let generation = GENERATION.with(Cell::get);
    render(&document);
    spawn_local(async move {
        let epoch = BOOTSTRAP_KEY_EPOCH_ID.to_string();
        let outcome = {
            let http = Http {
                token: snapshot.token.clone(),
            };
            let api = BridgeE2eApi::new(&http, &snapshot.origin);
            list_devices(&api, &epoch).await
        };
        if !current(generation) {
            return;
        }
        INFLIGHT.set(false);
        match outcome {
            Ok(entries) => {
                PANEL.with(|slot| {
                    let mut panel = slot.borrow_mut();
                    panel.visible = true;
                    panel.entries = entries;
                    panel.error = None;
                });
            }
            Err(_) => {
                PANEL.with(|slot| {
                    slot.borrow_mut().error = Some(labels().devices_error);
                });
            }
        }
        render(&document);
    });
}

/// What a conversion attempt ended with.
enum ConversionState {
    /// A device keypair was registered, approved and persisted.
    Converted(Box<FscpLocalMaterial>, String),
    /// The profile already carried a device identity (a race with another tab).
    Already(Option<String>),
    /// Nothing was written.
    Failed,
}

/// Gives this browser its own device keypair and registry row (`P6-2z`).
fn request_convert(document: Document) {
    let Some(snapshot) = bridge_snapshot() else {
        set_unavailable(&document);
        return;
    };
    if CONVERTING.replace(true) {
        return;
    }
    let Some(material) = device_panel_material() else {
        CONVERTING.set(false);
        set_unavailable(&document);
        return;
    };
    let generation = GENERATION.with(Cell::get);
    render(&document);
    spawn_local(async move {
        let epoch = BOOTSTRAP_KEY_EPOCH_ID.to_string();
        let profile_id = messaging_profile_id(&snapshot.origin);
        let outcome = {
            let http = Http {
                token: snapshot.token.clone(),
            };
            let api = BridgeE2eApi::new(&http, &snapshot.origin);
            let mut rng = WebRng;
            convert_legacy_device_identity(&api, &material, &snapshot.owner, &epoch, "", &mut rng)
                .await
        };
        let state = match outcome {
            Ok(FscpDeviceConversion::Converted {
                material,
                device_uuid,
            }) => {
                if persist_converted(&snapshot, &profile_id, &material).await {
                    ConversionState::Converted(material, device_uuid)
                } else {
                    ConversionState::Failed
                }
            }
            Ok(FscpDeviceConversion::AlreadyDeviceIdentity { device_uuid }) => {
                ConversionState::Already(device_uuid)
            }
            _ => ConversionState::Failed,
        };
        CONVERTING.set(false);
        if !current(generation) {
            return;
        }
        let labels = labels();
        match state {
            ConversionState::Converted(material, device_uuid) => {
                replace_open_material(*material);
                PANEL.with(|slot| {
                    let mut panel = slot.borrow_mut();
                    panel.current = Some(device_uuid);
                    panel.can_convert = false;
                    panel.notice = Some(labels.devices_converted);
                    panel.error = None;
                });
                render(&document);
                request_refresh(document);
            }
            ConversionState::Already(device_uuid) => {
                PANEL.with(|slot| {
                    let mut panel = slot.borrow_mut();
                    if device_uuid.is_some() {
                        panel.current = device_uuid;
                    }
                    panel.can_convert = false;
                    panel.notice = Some(labels.devices_converted);
                    panel.error = None;
                });
                render(&document);
                request_refresh(document);
            }
            ConversionState::Failed => {
                PANEL.with(|slot| {
                    slot.borrow_mut().error = Some(labels.devices_error);
                });
                render(&document);
            }
        }
    });
}

/// Writes the converted profile under the cross-tab owner gate.
async fn persist_converted(
    snapshot: &BridgeSnapshot,
    profile_id: &str,
    material: &FscpLocalMaterial,
) -> bool {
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
        .is_ok()
}

/// Opens the approve confirmation of one pending row.
fn request_approve(document: Document, device_uuid: String) {
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        if panel
            .entries
            .iter()
            .any(|entry| entry.device_uuid == device_uuid)
        {
            panel.confirm_approve = Some(device_uuid);
            panel.confirm_recovery = None;
            panel.notice = None;
            panel.error = None;
        }
    });
    render(&document);
}

/// Cancels whichever confirmation is open for one row.
fn cancel_confirm(document: Document, device_uuid: String) {
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        if panel.confirm_approve.as_deref() == Some(device_uuid.as_str()) {
            panel.confirm_approve = None;
        }
        if panel.confirm_recovery.as_deref() == Some(device_uuid.as_str()) {
            panel.confirm_recovery = None;
        }
    });
    render(&document);
}

/// Runs the approve request after the user confirmed the fingerprint.
fn confirm_approve(document: Document, device_uuid: String) {
    let Some(snapshot) = bridge_snapshot() else {
        set_unavailable(&document);
        return;
    };
    let Some(material) = device_panel_material() else {
        return;
    };
    let Some(epoch) = PANEL.with(|slot| {
        slot.borrow()
            .entries
            .iter()
            .find(|entry| entry.device_uuid == device_uuid)
            .map(|entry| entry.key_epoch_id.clone())
    }) else {
        return;
    };
    if APPROVING.with(|slot| slot.borrow().is_some()) {
        return;
    }
    PANEL.with(|slot| slot.borrow_mut().confirm_approve = None);
    APPROVING.with(|slot| *slot.borrow_mut() = Some(device_uuid.clone()));
    PANEL.with(|slot| slot.borrow_mut().error = None);
    render(&document);
    let generation = GENERATION.with(Cell::get);
    spawn_local(async move {
        let outcome = {
            let http = Http {
                token: snapshot.token.clone(),
            };
            let api = BridgeE2eApi::new(&http, &snapshot.origin);
            approve_pending_device(&api, &material, &snapshot.owner, &epoch, &device_uuid).await
        };
        if !current(generation) {
            return;
        }
        APPROVING.with(|slot| *slot.borrow_mut() = None);
        match outcome {
            Ok(approval) => {
                PANEL.with(|slot| {
                    let mut panel = slot.borrow_mut();
                    if let Some(entry) = panel
                        .entries
                        .iter_mut()
                        .find(|entry| entry.device_uuid == approval.device_uuid)
                    {
                        entry.status = FscpDeviceStatus::Active;
                    }
                    panel.approval_token = approval.trusted_device_approval_token.clone();
                    panel.approval_token_device = Some(approval.device_uuid.clone());
                    panel.notice = Some(labels().devices_approved);
                    panel.confirm_recovery = Some(approval.device_uuid.clone());
                    panel.error = None;
                });
            }
            Err(_) => {
                PANEL.with(|slot| {
                    slot.borrow_mut().error = Some(labels().devices_error);
                });
            }
        }
        render(&document);
    });
}

/// Opens the recovery-delivery confirmation of one active row.
fn request_recovery(document: Document, device_uuid: String) {
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        if panel
            .entries
            .iter()
            .any(|entry| entry.device_uuid == device_uuid)
        {
            panel.confirm_recovery = Some(device_uuid);
            panel.confirm_approve = None;
            panel.notice = None;
            panel.error = None;
        }
    });
    render(&document);
}

/// Delivers the D2D recovery envelope after the user confirmed the target.
fn confirm_recovery(document: Document, device_uuid: String) {
    let Some(snapshot) = bridge_snapshot() else {
        set_unavailable(&document);
        return;
    };
    let Some(material) = device_panel_material() else {
        return;
    };
    let Some(epoch) = PANEL.with(|slot| {
        slot.borrow()
            .entries
            .iter()
            .find(|entry| entry.device_uuid == device_uuid)
            .map(|entry| entry.key_epoch_id.clone())
    }) else {
        return;
    };
    if !is_bootstrap_epoch(&epoch) {
        return;
    }
    if RECOVERING.with(|slot| slot.borrow().is_some()) {
        return;
    }
    PANEL.with(|slot| {
        let mut panel = slot.borrow_mut();
        panel.confirm_recovery = None;
        panel.notice = None;
        panel.error = None;
    });
    RECOVERING.with(|slot| *slot.borrow_mut() = Some(device_uuid.clone()));
    render(&document);
    let generation = GENERATION.with(Cell::get);
    spawn_local(async move {
        let approval_token = PANEL.with(|slot| {
            let panel = slot.borrow();
            panel
                .approval_token_device
                .as_deref()
                .filter(|known| *known == device_uuid)
                .and_then(|_| panel.approval_token.clone())
        });
        let outcome = deliver_recovery(
            &snapshot,
            &material,
            &epoch,
            &device_uuid,
            approval_token.as_deref(),
        )
        .await;
        if !current(generation) {
            return;
        }
        RECOVERING.with(|slot| *slot.borrow_mut() = None);
        let labels = labels();
        match outcome {
            Ok(delivery) => {
                let expires = format_time(&document, &delivery.expires_at);
                let notice =
                    fill_placeholders(&labels.devices_recovery_sent, &[("expires", &expires)]);
                PANEL.with(|slot| {
                    let mut panel = slot.borrow_mut();
                    panel.notice = Some(notice);
                    panel.error = None;
                });
            }
            Err(_) => {
                PANEL.with(|slot| {
                    slot.borrow_mut().error = Some(labels.devices_recovery_error);
                });
            }
        }
        render(&document);
    });
}

/// Builds and posts the recovery envelope of this device for one target row.
async fn deliver_recovery(
    snapshot: &BridgeSnapshot,
    material: &FscpLocalMaterial,
    epoch: &str,
    device_uuid: &str,
    approval_token: Option<&str>,
) -> Result<FscpRecoveryDelivery, FscpRecoveryError> {
    let payload = recovery_payload_from_local_material(material, epoch)?;
    let source_uuid = material
        .device_uuid_from_server()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or(FscpRecoveryError::NotRegistered)?;
    let http = Http {
        token: snapshot.token.clone(),
    };
    let api = BridgeE2eApi::new(&http, &snapshot.origin);
    let mut rng = WebRng;
    deliver_recovery_envelope(
        &api,
        &DeliverRecoveryParams {
            owner_user_uuid: &snapshot.owner,
            key_epoch_id: epoch,
            source_device_uuid: source_uuid,
            source_device_signing_private_key: material.device_signing_private_key(),
            target_device_uuid: device_uuid,
            payload: &payload,
            trusted_device_approval_token: approval_token,
        },
        &mut rng,
    )
    .await
}

/// Short-lived duplicate of the open material for one device-registry request.
fn duplicate(material: &FscpLocalMaterial) -> FscpLocalMaterial {
    material.with_device_uuid_from_server(material.device_uuid_from_server().map(str::to_owned))
}

struct Labels {
    devices_empty: String,
    devices_active: String,
    devices_pending: String,
    devices_revoked: String,
    devices_current: String,
    devices_approve: String,
    devices_approving: String,
    devices_approved: String,
    devices_error: String,
    devices_unavailable: String,
    devices_pending_self: String,
    devices_fingerprint: String,
    devices_confirm_approve: String,
    devices_cancel: String,
    devices_recovery: String,
    devices_recovery_sending: String,
    devices_recovery_confirm: String,
    devices_recovery_sent: String,
    devices_recovery_error: String,
    devices_convert: String,
    devices_converting: String,
    devices_converted: String,
}

fn labels() -> Labels {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Labels {
            devices_empty: String::new(),
            devices_active: String::new(),
            devices_pending: String::new(),
            devices_revoked: String::new(),
            devices_current: String::new(),
            devices_approve: String::new(),
            devices_approving: String::new(),
            devices_approved: String::new(),
            devices_error: String::new(),
            devices_unavailable: String::new(),
            devices_pending_self: String::new(),
            devices_fingerprint: String::new(),
            devices_confirm_approve: String::new(),
            devices_cancel: String::new(),
            devices_recovery: String::new(),
            devices_recovery_sending: String::new(),
            devices_recovery_confirm: String::new(),
            devices_recovery_sent: String::new(),
            devices_recovery_error: String::new(),
            devices_convert: String::new(),
            devices_converting: String::new(),
            devices_converted: String::new(),
        };
    };
    Labels {
        devices_empty: config_attr(&document, view::LABEL_DEVICES_EMPTY_ATTR),
        devices_active: config_attr(&document, view::LABEL_DEVICES_ACTIVE_ATTR),
        devices_pending: config_attr(&document, view::LABEL_DEVICES_PENDING_ATTR),
        devices_revoked: config_attr(&document, view::LABEL_DEVICES_REVOKED_ATTR),
        devices_current: config_attr(&document, view::LABEL_DEVICES_CURRENT_ATTR),
        devices_approve: config_attr(&document, view::LABEL_DEVICES_APPROVE_ATTR),
        devices_approving: config_attr(&document, view::LABEL_DEVICES_APPROVING_ATTR),
        devices_approved: config_attr(&document, view::LABEL_DEVICES_APPROVED_ATTR),
        devices_error: config_attr(&document, view::LABEL_DEVICES_ERROR_ATTR),
        devices_unavailable: config_attr(&document, view::LABEL_DEVICES_UNAVAILABLE_ATTR),
        devices_pending_self: config_attr(&document, view::LABEL_DEVICES_PENDING_SELF_ATTR),
        devices_fingerprint: config_attr(&document, view::LABEL_DEVICES_FINGERPRINT_ATTR),
        devices_confirm_approve: config_attr(&document, view::LABEL_DEVICES_CONFIRM_APPROVE_ATTR),
        devices_cancel: config_attr(&document, view::LABEL_DEVICES_CANCEL_ATTR),
        devices_recovery: config_attr(&document, view::LABEL_DEVICES_RECOVERY_ATTR),
        devices_recovery_sending: config_attr(&document, view::LABEL_DEVICES_RECOVERY_SENDING_ATTR),
        devices_recovery_confirm: config_attr(&document, view::LABEL_DEVICES_RECOVERY_CONFIRM_ATTR),
        devices_recovery_sent: config_attr(&document, view::LABEL_DEVICES_RECOVERY_SENT_ATTR),
        devices_recovery_error: config_attr(&document, view::LABEL_DEVICES_RECOVERY_ERROR_ATTR),
        devices_convert: config_attr(&document, view::LABEL_DEVICES_CONVERT_ATTR),
        devices_converting: config_attr(&document, view::LABEL_DEVICES_CONVERTING_ATTR),
        devices_converted: config_attr(&document, view::LABEL_DEVICES_CONVERTED_ATTR),
    }
}

fn render(document: &Document) {
    let labels = labels();
    let (
        visible,
        phase,
        status,
        error,
        notice,
        current_uuid,
        entries,
        approving,
        recovering,
        confirm_approve,
        confirm_recovery,
        is_active,
        can_convert,
        converting,
    ) = PANEL.with(|slot| {
        let panel = slot.borrow();
        let status = match panel.enrollment {
            Some(FscpEnrollmentState::Active) if panel.entries.len() <= 1 => {
                labels.devices_empty.clone()
            }
            Some(FscpEnrollmentState::Pending) => labels.devices_pending_self.clone(),
            Some(FscpEnrollmentState::Revoked) => labels.devices_revoked.clone(),
            Some(FscpEnrollmentState::Foreign | FscpEnrollmentState::Unknown(_)) => {
                labels.devices_unavailable.clone()
            }
            _ => String::new(),
        };
        (
            panel.visible,
            panel.phase(),
            status,
            panel.error.clone(),
            panel.notice.clone(),
            panel.current.clone(),
            panel.entries.clone(),
            APPROVING.with(|slot| slot.borrow().clone()),
            RECOVERING.with(|slot| slot.borrow().clone()),
            panel.confirm_approve.clone(),
            panel.confirm_recovery.clone(),
            matches!(panel.enrollment, Some(FscpEnrollmentState::Active)),
            panel.can_convert,
            CONVERTING.with(Cell::get),
        )
    });
    let can_approve = is_active && current_uuid.is_some() && device_panel_can_approve();

    if let Some(section) = document.get_element_by_id(view::DEVICES_ID) {
        let _ = section.set_attribute(view::DEVICE_STATE_ATTR, phase);
        toggle_element_hidden(&section, !visible);
        if INFLIGHT.with(Cell::get) {
            let _ = section.set_attribute("aria-busy", "true");
        } else {
            let _ = section.remove_attribute("aria-busy");
        }
    }
    set_text(document, view::DEVICES_STATUS_ID, &status);
    let error_text = error.or(notice).unwrap_or_default();
    set_text(document, view::DEVICES_ERROR_ID, &error_text);
    toggle_hidden(document, view::DEVICES_ERROR_ID, error_text.is_empty());
    if let Some(refresh) = document.get_element_by_id(view::DEVICES_REFRESH_ID) {
        if INFLIGHT.with(Cell::get) {
            let _ = refresh.set_attribute("disabled", "");
        } else {
            let _ = refresh.remove_attribute("disabled");
        }
    }
    let show_convert = visible && is_active && can_convert;
    toggle_hidden(document, view::DEVICES_CONVERT_HINT_ID, !show_convert);
    toggle_hidden(document, view::DEVICES_CONVERT_ID, !show_convert);
    if let Some(button) = document.get_element_by_id(view::DEVICES_CONVERT_ID) {
        let label = if converting {
            &labels.devices_converting
        } else {
            &labels.devices_convert
        };
        button.set_text_content(Some(label));
        if converting {
            let _ = button.set_attribute("disabled", "");
        } else {
            let _ = button.remove_attribute("disabled");
        }
    }
    let Some(list) = document.get_element_by_id(view::DEVICES_LIST_ID) else {
        return;
    };
    let node: &web_sys::Node = list.as_ref();
    node.set_text_content(Some(""));
    for entry in entries {
        let Ok(item) = document.create_element("li") else {
            continue;
        };
        let _ = item.set_attribute("class", "flora-chat__device");
        let _ = item.set_attribute("data-device", &entry.device_uuid);
        let _ = item.set_attribute("data-status", entry.status.as_str());
        let name = if entry.display_name.trim().is_empty() {
            short_uuid(&entry.device_uuid).to_string()
        } else {
            entry.display_name.trim().to_string()
        };
        append_span(document, &item, "flora-chat__device-name", &name);
        append_span(
            document,
            &item,
            "flora-chat__device-status",
            &status_label(&labels, &entry.status),
        );
        if current_uuid.as_deref() == Some(entry.device_uuid.as_str()) {
            append_span(
                document,
                &item,
                "flora-chat__device-current",
                &labels.devices_current,
            );
        }
        let fingerprint = device_fingerprint(&entry.signing_public_key_base64_url);
        append_span(
            document,
            &item,
            "flora-chat__device-fingerprint",
            &fill_placeholders(
                &labels.devices_fingerprint,
                &[("fingerprint", &fingerprint)],
            ),
        );
        let pending = matches!(entry.status, FscpDeviceStatus::Pending);
        let active = matches!(entry.status, FscpDeviceStatus::Active);
        // The shell profile carries the bootstrap epoch material only; sending it
        // labelled as another epoch would misrepresent the recovered key material.
        let recoverable_epoch = is_bootstrap_epoch(&entry.key_epoch_id);
        let is_self = current_uuid.as_deref() == Some(entry.device_uuid.as_str());
        if pending && can_approve && !is_self {
            if confirm_approve.as_deref() == Some(entry.device_uuid.as_str()) {
                append_span(
                    document,
                    &item,
                    "flora-chat__device-confirm",
                    &fill_placeholders(
                        &labels.devices_confirm_approve,
                        &[("fingerprint", &fingerprint)],
                    ),
                );
                append_action_button(
                    document,
                    &item,
                    "data-device-approve-confirm",
                    &entry.device_uuid,
                    &labels.devices_approve,
                    false,
                );
                append_action_button(
                    document,
                    &item,
                    "data-device-cancel",
                    &entry.device_uuid,
                    &labels.devices_cancel,
                    false,
                );
            } else {
                let running = approving.as_deref() == Some(entry.device_uuid.as_str());
                let button_label = if running {
                    &labels.devices_approving
                } else {
                    &labels.devices_approve
                };
                append_action_button(
                    document,
                    &item,
                    "data-device-approve",
                    &entry.device_uuid,
                    button_label,
                    running,
                );
            }
        }
        if active && recoverable_epoch && can_approve && !is_self {
            if confirm_recovery.as_deref() == Some(entry.device_uuid.as_str()) {
                append_span(
                    document,
                    &item,
                    "flora-chat__device-confirm",
                    &fill_placeholders(
                        &labels.devices_recovery_confirm,
                        &[("name", &name), ("fingerprint", &fingerprint)],
                    ),
                );
                append_action_button(
                    document,
                    &item,
                    "data-device-recovery-confirm",
                    &entry.device_uuid,
                    &labels.devices_recovery,
                    false,
                );
                append_action_button(
                    document,
                    &item,
                    "data-device-cancel",
                    &entry.device_uuid,
                    &labels.devices_cancel,
                    false,
                );
            } else {
                let running = recovering.as_deref() == Some(entry.device_uuid.as_str());
                let button_label = if running {
                    &labels.devices_recovery_sending
                } else {
                    &labels.devices_recovery
                };
                append_action_button(
                    document,
                    &item,
                    "data-device-recovery",
                    &entry.device_uuid,
                    button_label,
                    running,
                );
            }
        }
        let _ = list.append_child(&item);
    }
}

fn status_label(labels: &Labels, status: &FscpDeviceStatus) -> String {
    match status {
        FscpDeviceStatus::Active => labels.devices_active.clone(),
        FscpDeviceStatus::Pending => labels.devices_pending.clone(),
        FscpDeviceStatus::Revoked => labels.devices_revoked.clone(),
        FscpDeviceStatus::Unknown(value) => value.clone(),
    }
}

fn short_uuid(uuid: &str) -> &str {
    uuid.get(..8).unwrap_or(uuid)
}

fn is_bootstrap_epoch(epoch: &str) -> bool {
    epoch.eq_ignore_ascii_case(&BOOTSTRAP_KEY_EPOCH_ID.to_string())
}

fn append_action_button(
    document: &Document,
    item: &Element,
    attribute: &str,
    device_uuid: &str,
    label: &str,
    disabled: bool,
) {
    if let Ok(button) = document.create_element("button") {
        let _ = button.set_attribute("type", "button");
        let _ = button.set_attribute(attribute, device_uuid);
        if disabled {
            let _ = button.set_attribute("disabled", "");
        }
        button.set_text_content(Some(label));
        let _ = item.append_child(&button);
    }
}

fn append_span(document: &Document, item: &Element, class: &str, text: &str) {
    if let Ok(span) = document.create_element("span") {
        let _ = span.set_attribute("class", class);
        span.set_text_content(Some(text));
        let _ = item.append_child(&span);
    }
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
