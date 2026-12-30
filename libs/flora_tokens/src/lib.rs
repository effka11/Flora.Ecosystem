#![forbid(unsafe_code)]
//! Flora design tokens and i18n codegen scaffold (host-neutral `libs/flora_tokens`).
//!
//! Sources of truth: [`design/grid.json`](../../../design/grid.json) and
//! [`design/colors.json`](../../../design/colors.json) (ADR-04); i18n catalogs
//! live in `i18n/<locale>/*.json` (ICU MF1 subset, `choice-42`).
//!
//! Generated Rust design constants and CSS variables, their native Kotlin and
//! Swift mirrors, typed i18n key constants for Rust, Kotlin and Swift, plus
//! the placement artifacts rendered from the client trellis SoT, live under
//! `generated/` and are checked in. Regenerate with
//! `cargo run -p flora-tokens --bin flora-tokens-generate`; the parity test
//! fails when a generated file is stale or hand-edited.

mod design;
mod i18n;
mod trellis;
mod trellis_generate;

pub use design::*;
pub use i18n::*;
pub use trellis::*;
pub use trellis_generate::*;

/// `design/grid.json` as embedded text (parity tests and hosts).
pub const DESIGN_GRID_JSON: &str = include_str!("../../../design/grid.json");
/// `design/colors.json` as embedded text (parity tests and hosts).
pub const DESIGN_COLORS_JSON: &str = include_str!("../../../design/colors.json");
/// `i18n/en/common.json` as embedded text.
pub const I18N_EN_COMMON: &str = include_str!("../../../i18n/en/common.json");
/// `i18n/ru/common.json` as embedded text.
pub const I18N_RU_COMMON: &str = include_str!("../../../i18n/ru/common.json");
/// `i18n/ar/common.json` as embedded text.
pub const I18N_AR_COMMON: &str = include_str!("../../../i18n/ar/common.json");
/// `i18n/en/mobile.json` as embedded text.
pub const I18N_EN_MOBILE: &str = include_str!("../../../i18n/en/mobile.json");
/// `i18n/ru/mobile.json` as embedded text.
pub const I18N_RU_MOBILE: &str = include_str!("../../../i18n/ru/mobile.json");
/// `i18n/ar/mobile.json` as embedded text.
pub const I18N_AR_MOBILE: &str = include_str!("../../../i18n/ar/mobile.json");

include!("../generated/design_tokens.rs");
include!("../generated/i18n_keys.rs");

/// Checked-in `:root` CSS variables generated from `design/*.json`.
pub const TOKENS_CSS: &str = include_str!("../generated/tokens.css");

/// Checked-in placement classes generated from `design/layout/**`.
///
/// Every declared box of an authored layout becomes a
/// `.flora-trellis-<platform>-<surface>-<box>` rule; the shell appends these
/// classes to the matching elements so the resolved geometry lands in the DOM.
pub const TRELLIS_CSS: &str = include_str!("../generated/trellis.css");
