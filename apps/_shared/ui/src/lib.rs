#![forbid(unsafe_code)]
//! Flora web design-system scaffold (`apps/_shared/ui`, crate `flora-ui`).
//!
//! Sole UI substrate for Stage 2B web is Leptos (ADR-18/ADR-23); this scaffold
//! keeps components framework-agnostic until the P4-1b Leptos view layer. P4-1b
//! runtime i18n (`i18n`) now renders MF1 plural/selectordinal with the documented
//! `ru -> en` fallback. Tokens come from `libs/flora-tokens` (`design/*.json`
//! SoT); render trees use `libs/render-contracts`; hydration ids come from
//! `libs/view-id`.

mod components;
pub mod i18n;
#[cfg(any(feature = "leptos-ssr", feature = "leptos-hydrate"))]
pub mod leptos_view;
mod style_props;

pub use components::{
    ButtonProps, ButtonVariant, COMPONENT_CSS, CardProps, ComponentError, Heading, LinkProps,
    LinkVariant, ListKind, ListProps, StackDirection, StackGap, StackProps, TextProps, TextTone,
    button, card, link, list, list_item, stack, text, tone_token,
};
pub use i18n::{
    Catalog, I18nError, Locale, parse_catalog, plural_category, render, render_with_fallback,
};
pub use style_props::{StylePropError, StyleProps};
