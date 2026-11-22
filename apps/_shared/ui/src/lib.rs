#![forbid(unsafe_code)]
//! Flora web design-system scaffold (`apps/_shared/ui`, crate `flora-ui`).
//!
//! Sole UI substrate for Stage 2B web is Leptos (ADR-18/ADR-23); this scaffold
//! keeps components framework-agnostic until the P4-1b view layer. Tokens come
//! from `libs/flora-tokens` (`design/*.json` SoT); render trees use
//! `libs/render-contracts`; hydration ids come from `libs/view-id`.

mod components;
mod style_props;

pub use components::{
    ButtonProps, ButtonVariant, COMPONENT_CSS, CardProps, ComponentError, Heading, StackDirection,
    StackGap, StackProps, TextProps, TextTone, button, card, stack, text, tone_token,
};
pub use style_props::{StylePropError, StyleProps};
