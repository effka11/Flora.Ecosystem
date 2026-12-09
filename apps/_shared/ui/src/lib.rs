#![forbid(unsafe_code)]
//! Flora web design-system scaffold (`apps/_shared/ui`, crate `flora-ui`).
//!
//! Sole UI substrate for Stage 2B web is Leptos (ADR-18/ADR-23); this scaffold
//! keeps components framework-agnostic until the P4-1b Leptos view layer. P4-1b
//! runtime i18n (`i18n`) now renders MF1 plural/selectordinal with the documented
//! `ru -> en` fallback. Form primitives (`Field`/`Form`/`HiddenInput`) exist in
//! both the spec and Leptos layers; route/endpoint wiring is P6-1. Badge,
//! avatar and skeleton primitives cover the list/chat surfaces. Tokens come
//! from `libs/flora_tokens` (`design/*.json` SoT); render trees use
//! `libs/render_contracts`; hydration ids come from `libs/view_id`.

mod components;
pub mod i18n;
#[cfg(any(feature = "leptos-ssr", feature = "leptos-hydrate"))]
pub mod leptos_view;
mod style_props;

pub use components::{
    AvatarProps, AvatarSize, BadgeProps, BadgeTone, ButtonProps, ButtonType, ButtonVariant,
    COMPONENT_CSS, CardProps, CheckboxProps, ComponentError, FieldProps, FormMethod, FormProps,
    Heading, HiddenInputProps, InputType, LinkProps, LinkVariant, ListKind, ListProps,
    SelectOption, SelectProps, SkeletonProps, SkeletonShape, StackDirection, StackGap, StackProps,
    TextProps, TextTone, TextareaProps, avatar, badge, button, card, checkbox, field, form,
    hidden_input, link, list, list_item, select, skeleton, stack, text, textarea, tone_token,
    valid_field_identifier,
};
pub use i18n::{
    Catalog, I18nError, Locale, parse_catalog, plural_category, render, render_with_fallback,
};
pub use style_props::{StylePropError, StyleProps};
