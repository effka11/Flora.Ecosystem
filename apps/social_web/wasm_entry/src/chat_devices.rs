#![forbid(unsafe_code)]
// Listener slots hold `Closure<dyn FnMut(…)>` keep-alives by design, exactly like `web_chat`.
#![allow(clippy::type_complexity)]
//! Trusted-device registry panel of the `chat` route group (`P6-2u`).
//!
//! The panel reads the account's key-epoch device registry through the shell
//! bridge and lets an active device approve a pending one. It never signs
//! anything itself: registration, migration and the approve signature all live
//! in the I/O-free `flora-client-fscp` kernel, and this module only owns the DOM
//! state, the network adapter and the localized strings.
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
//! - Only a `Pending` row can be approved, and only while this device is
//!   `Active`; the kernel additionally refuses to approve without a stored
//!   server device id.

use std::cell::{Cell, RefCell};

use flora_client_web::fscp_profile::{
    BOOTSTRAP_KEY_EPOCH_ID, FscpDeviceEnrollment, FscpDeviceEntry, FscpDeviceError,
    FscpDeviceStatus, FscpEnrollmentState, FscpLocalMaterial, approve_pending_device,
    ensure_registered_device, list_devices,
};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Document, Element, Event};

use social_web_view::messaging as view;

use crate::chat_api::{BridgeE2eApi, JsonHttp};
use crate::web_chat::{
    bridge_snapshot, config_attr, device_panel_can_approve, device_panel_material, request,
};

thread_local! {
    /// What the panel paints now.
    static PANEL: RefCell<Panel> = const { RefCell::new(Panel::new()) };
    /// One registry request at a time.
    static INFLIGHT: Cell<bool> = const { Cell::new(false) };
    /// The pending device an approve request is running for.
    static APPROVING: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Bumped on every unlock and every clear; a late response for an older
    /// generation never repaints.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Delegated approve listener of the device list.
    static LIST_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Reload listener of the panel.
    static REFRESH_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
}

/// What the panel knows and shows.
struct Panel {
    visible: bool,
    enrollment: Option<FscpEnrollmentState>,
    current: Option<String>,
    entries: Vec<FscpDeviceEntry>,
    error: Option<String>,
    notice: Option<String>,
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
            let Ok(Some(button)) = target.closest("[data-device-approve]") else {
                return;
            };
            let Some(device_uuid) = button.get_attribute("data-device-approve") else {
                return;
            };
            request_approve(document.clone(), device_uuid);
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
        apply_enrollment(&document, outcome);
    });
}

/// Drops the panel state and hides it; called when the keys close.
pub(crate) fn clear(document: &Document) {
    GENERATION.with(|value| value.update(|generation| generation.wrapping_add(1)));
    INFLIGHT.set(false);
    APPROVING.with(|slot| *slot.borrow_mut() = None);
    PANEL.with(|slot| *slot.borrow_mut() = Panel::reset());
    render(document);
}

fn current(generation: u64) -> bool {
    GENERATION.with(Cell::get) == generation
}

fn apply_enrollment(document: &Document, outcome: Result<FscpDeviceEnrollment, FscpDeviceError>) {
    match outcome {
        Ok(enrollment) => {
            PANEL.with(|slot| {
                let mut panel = slot.borrow_mut();
                panel.visible = true;
                panel.enrollment = Some(enrollment.state.clone());
                panel.current = enrollment.device_uuid;
                panel.entries = enrollment.devices;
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

fn request_approve(document: Document, device_uuid: String) {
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
                    panel.notice = Some(labels().devices_approved);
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

/// Short-lived duplicate of the open material for one approve request.
fn duplicate(material: &FscpLocalMaterial) -> FscpLocalMaterial {
    FscpLocalMaterial::new(
        *material.agreement_private_key(),
        *material.signing_private_key(),
        material.device_uuid_from_server().map(str::to_owned),
    )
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
    }
}

fn render(document: &Document) {
    let labels = labels();
    let (visible, phase, status, error, notice, current_uuid, entries, approving, is_active) =
        PANEL.with(|slot| {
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
                matches!(panel.enrollment, Some(FscpEnrollmentState::Active)),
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
        let pending = matches!(entry.status, FscpDeviceStatus::Pending);
        let is_self = current_uuid.as_deref() == Some(entry.device_uuid.as_str());
        if pending && can_approve && !is_self {
            let running = approving.as_deref() == Some(entry.device_uuid.as_str());
            let button_label = if running {
                &labels.devices_approving
            } else {
                &labels.devices_approve
            };
            if let Ok(button) = document.create_element("button") {
                let _ = button.set_attribute("type", "button");
                let _ = button.set_attribute("data-device-approve", &entry.device_uuid);
                if running {
                    let _ = button.set_attribute("disabled", "");
                }
                button.set_text_content(Some(button_label));
                let _ = item.append_child(&button);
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
