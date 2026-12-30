//! Production-import dry-run facade for the `fscp` profile (`P3-4b`).
//!
//! The shadow import writes `social.web.shadow.v1`; the production import (`W2c2`) stays behind the
//! keyring/meta MAC and `FscpEpochCheck` gate. This facade is the rehearsal the driver calls before
//! that gate opens:
//!
//! - the plan comes from the same driver payload `applyShadowImport` takes, so the dry run and the
//!   real import decide identically (`flora-client-fscp-state::import::plan_from_json`);
//! - the store is opened for the plan's own `profile_id` — the caller passes `social.web.v1` — and
//!   the namespace is part of every IndexedDB key, so shadow envelopes are invisible here;
//! - [`flora_client_fscp_state::dry_run::dry_run_production_import`] borrows the store, so no write
//!   is reachable, and the driver never wipes a legacy source.
//!
//! The output is `{accountId, profileId, wouldWrite, alreadyPresent}`; kind names are the frozen
//! wire strings.

use flora_client_fscp_state::dry_run::dry_run_production_import;
use flora_client_fscp_state::import::plan_from_json;
use wasm_bindgen::prelude::wasm_bindgen;

use super::state_store::IdbStateStore;

/// Rehearse the production import from the driver's JSON and report what it would write.
///
/// Input is the driver payload accepted by `planFromJson`/`applyShadowImport` with the production
/// `profileId`; output is `{accountId, profileId, wouldWrite, alreadyPresent}`. No envelope, no key
/// ring record and no legacy source is written.
///
/// # Errors
///
/// Throws a message when the input is not JSON, the planner rejects the account/owner, IndexedDB is
/// unavailable or a stored envelope has an unknown newer version — never key material or plaintext.
#[wasm_bindgen(js_name = dryRunProductionImport)]
pub async fn dry_run_production_import_facade(
    input_json: &str,
) -> Result<String, wasm_bindgen::JsValue> {
    let to_js = |error: &dyn std::fmt::Display| wasm_bindgen::JsValue::from_str(&error.to_string());

    let value: serde_json::Value = serde_json::from_str(input_json)
        .map_err(|_| wasm_bindgen::JsValue::from_str("dry-run input is not JSON"))?;
    let plan = plan_from_json(&value).map_err(|error| to_js(&error))?;
    let store = IdbStateStore::open(&plan.profile_id)
        .await
        .map_err(|error| to_js(&error))?;
    let rehearsal = dry_run_production_import(&store, &plan)
        .await
        .map_err(|error| to_js(&error))?;

    Ok(rehearsal.to_json().to_string())
}
