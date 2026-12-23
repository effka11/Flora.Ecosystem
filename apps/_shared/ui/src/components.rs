//! Token-driven component scaffold: Button, Text, Card, Stack.
//!
//! Components return host-neutral [`render_contracts::Element`] trees with
//! canonical `flora-ui-*` classes and validated attributes. The Leptos view
//! layer (P4-1b) renders these specs; CSP-relevant dynamic values go through
//! [`crate::StyleProps`], never inline `style`.

use flora_tokens::{COLOR_SIGNAL, COLOR_TEXT_SECONDARY, COLOR_WHITE_TEMPLATE};
use render_contracts::{Element, RenderError, RenderNode, Tag};
use thiserror::Error;
use view_id::NodeId;

/// Baseline CSS for the scaffold components.
///
/// Values come from `flora-tokens` CSS variables only; the component set stays
/// dependency-free so the P4-1b view layer can reuse it as-is.
pub const COMPONENT_CSS: &str = r#"
.flora-ui-text { margin: 0; color: var(--flora-white-template); }
.flora-ui-text--secondary { color: var(--flora-text-secondary); }
.flora-ui-text--signal { color: var(--flora-signal); }
.flora-ui-card {
  background: var(--flora-accent-dark);
  border-radius: var(--flora-sPx-8);
  padding: var(--flora-grid-step);
}
.flora-ui-stack { display: flex; flex-direction: column; }
.flora-ui-stack--horizontal { flex-direction: row; flex-wrap: wrap; align-items: center; }
.flora-ui-stack--gap-fine { gap: var(--flora-grid-step-fine); }
.flora-ui-stack--gap-grid { gap: var(--flora-grid-step); }
.flora-ui-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: var(--flora-grid-step-fine);
  min-height: var(--flora-sPx-24);
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
  border-radius: var(--flora-sPx-8);
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-ui-button--primary {
  background: var(--flora-accent);
  border-color: var(--flora-accent);
  color: var(--flora-on-accent);
}
.flora-ui-button--secondary { border-color: var(--flora-text-secondary); }
.flora-ui-button--ghost { border-color: transparent; }
.flora-ui-button--danger { border-color: var(--flora-signal); color: var(--flora-signal); }
.flora-ui-button:disabled, .flora-ui-button[disabled] { opacity: 0.6; cursor: not-allowed; }
.flora-ui-link { color: var(--flora-accent); text-decoration: underline; text-underline-offset: var(--flora-sPx-3); }
.flora-ui-link:hover { color: var(--flora-white-template); }
.flora-ui-link--nav { display: inline-block; padding: var(--flora-grid-step-fine) var(--flora-sPx-8); }
.flora-ui-link--brand { font-weight: 600; text-decoration: none; }
.flora-ui-list { margin: 0; padding-inline-start: var(--flora-grid-step); }
.flora-ui-list--plain { list-style: none; padding: 0; }
.flora-ui-list-item + .flora-ui-list-item { margin-block-start: var(--flora-grid-step-fine); }
.flora-ui-form { display: flex; flex-direction: column; gap: var(--flora-grid-step); }
.flora-ui-field { display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); }
.flora-ui-field__label { color: var(--flora-white-template); font-weight: 600; }
.flora-ui-input {
  min-height: var(--flora-sPx-24);
  padding: var(--flora-grid-step-fine) var(--flora-sPx-8);
  border: 1px solid var(--flora-text-secondary);
  border-radius: var(--flora-sPx-8);
  background: var(--flora-bg);
  color: var(--flora-white-template);
  font: inherit;
}
.flora-ui-input--invalid { border-color: var(--flora-signal); }
.flora-ui-textarea { min-height: calc(var(--flora-grid-step) * 6); resize: vertical; }
.flora-ui-select { cursor: pointer; }
.flora-ui-checkbox-row { display: flex; align-items: center; gap: var(--flora-grid-step-fine); }
.flora-ui-checkbox { inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); accent-color: var(--flora-accent); }
.flora-ui-checkbox--invalid { outline: 1px solid var(--flora-signal); }
.flora-ui-field__hint { margin: 0; color: var(--flora-text-secondary); }
.flora-ui-field__error { margin: 0; color: var(--flora-signal); }
.flora-ui-form__actions { display: flex; flex-wrap: wrap; gap: var(--flora-grid-step-fine); }
.flora-ui-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  line-height: 1;
  font-variant-numeric: tabular-nums;
  color: var(--flora-text-secondary);
}
.flora-ui-badge--accent { color: var(--flora-accent); }
.flora-ui-badge--signal { color: var(--flora-signal); }
.flora-ui-badge--dot {
  inline-size: var(--flora-sPx-8);
  block-size: var(--flora-sPx-8);
  border-radius: 50%;
  background: currentColor;
}
.flora-ui-avatar {
  display: inline-flex;
  flex-shrink: 0;
  inline-size: calc(3 * var(--flora-grid-step));
  block-size: calc(3 * var(--flora-grid-step));
  border-radius: 50%;
  overflow: hidden;
  vertical-align: top;
}
.flora-ui-avatar--small {
  inline-size: calc(2 * var(--flora-grid-step));
  block-size: calc(2 * var(--flora-grid-step));
}
.flora-ui-avatar--large {
  inline-size: calc(4 * var(--flora-grid-step));
  block-size: calc(4 * var(--flora-grid-step));
}
.flora-ui-avatar__image { display: block; inline-size: 100%; block-size: 100%; object-fit: cover; }
.flora-ui-avatar__initials {
  display: flex;
  align-items: center;
  justify-content: center;
  inline-size: 100%;
  block-size: 100%;
  background: var(--flora-accent-dark);
  color: var(--flora-accent);
  font-weight: 300;
  font-size: var(--flora-sPx-12);
}
.flora-ui-avatar--small .flora-ui-avatar__initials { font-size: var(--flora-sPx-10); }
.flora-ui-avatar--large .flora-ui-avatar__initials { font-size: var(--flora-sPx-16); }
.flora-ui-skeleton { display: block; border-radius: var(--flora-grid-step-fine); background: var(--flora-accent-dark); }
.flora-ui-skeleton--line { block-size: calc(2 * var(--flora-grid-step-fine)); }
.flora-ui-skeleton--block { min-block-size: calc(3 * var(--flora-grid-step)); }
.flora-ui-skeleton--circle {
  inline-size: calc(3 * var(--flora-grid-step));
  block-size: calc(3 * var(--flora-grid-step));
  border-radius: 50%;
}
.flora-ui-divider { border: 0; }
.flora-ui-divider--horizontal {
  inline-size: 100%;
  block-size: 1px;
  background: var(--flora-text-secondary);
  opacity: 0.4;
}
.flora-ui-divider--vertical {
  inline-size: 1px;
  align-self: stretch;
  background: var(--flora-text-secondary);
  opacity: 0.4;
}
.flora-ui-spinner { display: inline-flex; align-items: center; justify-content: center; }
.flora-ui-spinner--sm { inline-size: var(--flora-sPx-18); block-size: var(--flora-sPx-18); }
.flora-ui-spinner--md { inline-size: var(--flora-sPx-24); block-size: var(--flora-sPx-24); }
.flora-ui-spinner--lg {
  inline-size: calc(2 * var(--flora-sPx-18));
  block-size: calc(2 * var(--flora-sPx-18));
}
.flora-ui-spinner__ring {
  inline-size: 100%;
  block-size: 100%;
  border: 2px solid var(--flora-text-secondary);
  border-block-start-color: var(--flora-accent);
  border-radius: 50%;
  animation: flora-ui-spin 0.8s linear infinite;
}
@keyframes flora-ui-spin { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) { .flora-ui-spinner__ring { animation: none; } }
.flora-ui-empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step);
  text-align: center;
}
.flora-ui-empty-state__title { margin: 0; color: var(--flora-white-template); }
.flora-ui-empty-state__description { margin: 0; color: var(--flora-text-secondary); }
.flora-ui-chip {
  display: inline-flex;
  align-items: center;
  min-height: var(--flora-sPx-18);
  padding: 0 var(--flora-grid-step-fine);
  border-radius: var(--flora-sPx-8);
}
.flora-ui-chip--neutral { background: var(--flora-accent-dark); color: var(--flora-white-template); }
.flora-ui-chip--accent { background: var(--flora-accent); color: var(--flora-on-accent); }
.flora-ui-alert {
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
  border-radius: var(--flora-sPx-8);
}
.flora-ui-alert__title { margin: 0; font-weight: 600; color: var(--flora-white-template); }
.flora-ui-alert__message { margin: 0; color: var(--flora-white-template); }
.flora-ui-alert--info { border-color: var(--flora-text-secondary); }
.flora-ui-alert--success { border-color: var(--flora-accent); }
.flora-ui-alert--warning { border-color: var(--flora-signal); }
.flora-ui-alert--error { border-color: var(--flora-signal-solid); }
.flora-ui-pagination { display: flex; align-items: center; gap: var(--flora-grid-step-fine); }
.flora-ui-pagination__link {
  display: inline-block;
  min-height: var(--flora-sPx-24);
  padding: var(--flora-grid-step-fine) var(--flora-sPx-8);
  border: 1px solid var(--flora-text-secondary);
  border-radius: var(--flora-sPx-8);
  color: var(--flora-white-template);
  text-decoration: none;
}
.flora-ui-pagination__link:hover { border-color: var(--flora-accent); color: var(--flora-accent); }
.flora-ui-stat { display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); }
.flora-ui-stat__value { color: var(--flora-white-template); font-size: var(--flora-sPx-18); font-weight: 600; }
.flora-ui-stat__label { color: var(--flora-text-secondary); }
.flora-ui-table { width: 100%; border-collapse: collapse; }
.flora-ui-table__caption { margin-block-end: var(--flora-grid-step-fine); color: var(--flora-white-template); font-weight: 600; text-align: start; }
.flora-ui-table__head, .flora-ui-table__cell { padding: var(--flora-grid-step-fine) var(--flora-sPx-8); border-block-end: 1px solid var(--flora-text-secondary); text-align: start; }
.flora-ui-table__head { color: var(--flora-white-template); font-weight: 600; }
.flora-ui-table__cell { color: var(--flora-white-template); }
.flora-ui-breadcrumbs__list { display: flex; flex-wrap: wrap; align-items: center; gap: var(--flora-grid-step-fine); margin: 0; padding: 0; list-style: none; }
.flora-ui-breadcrumbs__link { color: var(--flora-accent); text-decoration: underline; text-underline-offset: var(--flora-sPx-3); }
.flora-ui-breadcrumbs__current { color: var(--flora-text-secondary); }
.flora-ui-progress { inline-size: 100%; block-size: var(--flora-sPx-8); accent-color: var(--flora-accent); }
.flora-ui-tabs__list { display: flex; flex-wrap: wrap; gap: var(--flora-grid-step-fine); }
.flora-ui-tabs__tab {
  min-height: var(--flora-sPx-24);
  padding: var(--flora-grid-step-fine) var(--flora-sPx-8);
  border: 1px solid transparent;
  background: transparent;
  color: var(--flora-text-secondary);
  font: inherit;
  cursor: pointer;
}
.flora-ui-tabs__tab--active { border-color: var(--flora-accent); color: var(--flora-white-template); }
.flora-ui-tooltip {
  display: inline-block;
  padding: var(--flora-grid-step-fine) var(--flora-sPx-8);
  border-radius: var(--flora-sPx-8);
  background: var(--flora-accent-dark);
  color: var(--flora-white-template);
}
.flora-ui-dialog {
  padding: var(--flora-grid-step);
  background: var(--flora-accent-dark);
  border-radius: var(--flora-sPx-8);
}
.flora-ui-dialog__title { margin: 0; font-weight: 600; color: var(--flora-white-template); }
.flora-ui-dialog__body { margin: 0; color: var(--flora-text-secondary); }
.flora-ui-menu {
  display: flex;
  flex-direction: column;
  gap: var(--flora-grid-step-fine);
  padding: var(--flora-grid-step-fine);
  background: var(--flora-accent-dark);
  border-radius: var(--flora-sPx-8);
}
.flora-ui-menu__item {
  text-align: start;
  padding: var(--flora-grid-step-fine) var(--flora-sPx-8);
  border: 0;
  background: transparent;
  color: var(--flora-white-template);
  font: inherit;
  cursor: pointer;
}
.flora-ui-menu__item--danger { color: var(--flora-signal); }
.flora-ui-radio-group { display: flex; flex-direction: column; gap: var(--flora-grid-step-fine); }
.flora-ui-radio-row { display: flex; align-items: center; gap: var(--flora-grid-step-fine); }
.flora-ui-radio {
  inline-size: var(--flora-sPx-18);
  block-size: var(--flora-sPx-18);
  accent-color: var(--flora-accent);
}
.flora-ui-radio__label { color: var(--flora-white-template); }
.flora-ui-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: var(--flora-grid-step-fine);
  cursor: pointer;
}
.flora-ui-switch__input {
  position: absolute;
  inline-size: var(--flora-sPx-2);
  block-size: var(--flora-sPx-2);
  opacity: 0;
}
.flora-ui-switch__track {
  position: relative;
  flex-shrink: 0;
  inline-size: calc(2 * var(--flora-sPx-18));
  block-size: var(--flora-sPx-18);
  border-radius: var(--flora-sPx-10);
  background: var(--flora-gray);
}
.flora-ui-switch__track::after {
  content: "";
  position: absolute;
  inset-block-start: var(--flora-sPx-2);
  inset-inline-start: var(--flora-sPx-2);
  inline-size: calc(var(--flora-sPx-18) - 2 * var(--flora-sPx-2));
  block-size: calc(var(--flora-sPx-18) - 2 * var(--flora-sPx-2));
  border-radius: 50%;
  background: var(--flora-white-template);
}
.flora-ui-switch__input:checked + .flora-ui-switch__track { background: var(--flora-accent); }
.flora-ui-switch__input:checked + .flora-ui-switch__track::after {
  inset-inline-start: calc(var(--flora-sPx-18) + var(--flora-sPx-2));
}
.flora-ui-switch__input:focus-visible + .flora-ui-switch__track {
  outline: 1px solid var(--flora-accent);
}
.flora-ui-switch__label { color: var(--flora-white-template); }
.flora-ui-toast {
  padding: var(--flora-grid-step-fine) var(--flora-grid-step);
  border: 1px solid var(--flora-text-secondary);
  border-radius: var(--flora-sPx-8);
  background: var(--flora-accent-dark);
}
.flora-ui-toast__title { margin: 0; font-weight: 600; color: var(--flora-white-template); }
.flora-ui-toast__message { margin: 0; color: var(--flora-text-secondary); }
.flora-ui-toast--info { border-color: var(--flora-text-secondary); }
.flora-ui-toast--success { border-color: var(--flora-accent); }
.flora-ui-toast--warning { border-color: var(--flora-signal); }
.flora-ui-toast--error { border-color: var(--flora-signal-solid); }
"#;

/// Component build error.
#[derive(Debug, Error)]
pub enum ComponentError {
    /// The underlying element contract rejected a value.
    #[error(transparent)]
    Render(#[from] RenderError),
    /// A form field id/name is not a safe HTML identifier.
    #[error("invalid form field identifier {0:?}")]
    InvalidFieldIdentifier(String),
    /// A badge contradicts its own contract (dot with text, empty label).
    #[error("invalid badge: {0}")]
    InvalidBadge(String),
    /// An avatar lacks a display name or a fallback when the image is absent.
    #[error("invalid avatar: {0}")]
    InvalidAvatar(String),
    /// A spinner lacks an accessible label.
    #[error("invalid spinner: {0}")]
    InvalidSpinner(String),
    /// An empty state lacks a title.
    #[error("invalid empty state: {0}")]
    InvalidEmptyState(String),
    /// A chip lacks a visible label.
    #[error("invalid chip: {0}")]
    InvalidChip(String),
    /// An alert lacks a message.
    #[error("invalid alert: {0}")]
    InvalidAlert(String),
    /// A pagination nav lacks a label or a usable link.
    #[error("invalid pagination: {0}")]
    InvalidPagination(String),
    /// A stat lacks a value or a label.
    #[error("invalid stat: {0}")]
    InvalidStat(String),
    /// A table lacks a caption, columns, a column label, or row cells matching the columns.
    #[error("invalid table: {0}")]
    InvalidTable(String),
    /// Breadcrumbs lack a nav label, items, an item label, or put the current item in the middle.
    #[error("invalid breadcrumbs: {0}")]
    InvalidBreadcrumbs(String),
    /// A progress bar lacks an accessible label or exceeds its 100 maximum.
    #[error("invalid progress: {0}")]
    InvalidProgress(String),
    /// A tab list lacks a label or items, or a tab id/label/controls pair is unusable.
    #[error("invalid tabs: {0}")]
    InvalidTabs(String),
    /// A tooltip lacks a safe id or text.
    #[error("invalid tooltip: {0}")]
    InvalidTooltip(String),
    /// A dialog lacks a usable label, body, or title.
    #[error("invalid dialog: {0}")]
    InvalidDialog(String),
    /// A menu lacks a usable label, item list, or item label.
    #[error("invalid menu: {0}")]
    InvalidMenu(String),
    /// A radio group has an unusable name, options, or selection.
    #[error("invalid radio group: {0}")]
    InvalidRadioGroup(String),
    /// A switch lacks a label or has an unusable name.
    #[error("invalid switch: {0}")]
    InvalidSwitch(String),
    /// A toast lacks a message or has a blank title.
    #[error("invalid toast: {0}")]
    InvalidToast(String),
}

/// Button visual variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Accent-filled primary action.
    Primary,
    /// Bordered secondary action.
    Secondary,
    /// Text-only action.
    Ghost,
    /// Destructive action (`--flora-signal` family).
    Danger,
}

impl ButtonVariant {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Ghost => "ghost",
            Self::Danger => "danger",
        }
    }
}

/// Native button type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonType {
    /// Non-submitting action (`type="button"`).
    Button,
    /// Form submit (`type="submit"`).
    Submit,
    /// Form reset (`type="reset"`).
    Reset,
}

impl ButtonType {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Submit => "submit",
            Self::Reset => "reset",
        }
    }
}

/// Button props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonProps {
    /// Visible label (catalog text; escaped by the renderer).
    pub label: String,
    /// Visual variant.
    pub variant: ButtonVariant,
    /// Native type; forms need `Submit`.
    pub button_type: ButtonType,
    /// Disabled state (sets `disabled` and `aria-disabled`).
    pub disabled: bool,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl ButtonProps {
    /// Primary button with the given label.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            variant: ButtonVariant::Primary,
            button_type: ButtonType::Button,
            disabled: false,
            node_id: None,
        }
    }
}

/// Text tones mapped to generated design tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextTone {
    /// Primary text (`Cold Silver`).
    Primary,
    /// Secondary text (`Silver 80%`).
    Secondary,
    /// Signal colour (errors, destructive hints).
    Signal,
}

impl TextTone {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Signal => "signal",
        }
    }
}

/// Heading level for [`TextProps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
    /// `<h1>`
    H1,
    /// `<h2>`
    H2,
    /// `<h3>`
    H3,
}

/// Text props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextProps {
    /// Text content (escaped by the renderer).
    pub content: String,
    /// Tone.
    pub tone: TextTone,
    /// Heading level; `None` renders a paragraph.
    pub heading: Option<Heading>,
}

impl TextProps {
    /// Paragraph with primary tone.
    #[must_use]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            tone: TextTone::Primary,
            heading: None,
        }
    }
}

/// Card props.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardProps {
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
    /// Card content.
    pub children: Vec<RenderNode>,
}

/// Stack direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackDirection {
    /// Column layout.
    Vertical,
    /// Row layout.
    Horizontal,
}

/// Stack gap taken from the grid quantum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackGap {
    /// No gap.
    None,
    /// One fine cell (`5 * s`).
    Fine,
    /// One primary cell (`15 * s`).
    Grid,
}

/// Stack props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackProps {
    /// Direction.
    pub direction: StackDirection,
    /// Gap.
    pub gap: StackGap,
    /// Children.
    pub children: Vec<RenderNode>,
}

impl Default for StackProps {
    fn default() -> Self {
        Self {
            direction: StackDirection::Vertical,
            gap: StackGap::None,
            children: Vec::new(),
        }
    }
}

/// Token colour for a text tone (hosts that need the raw value).
#[must_use]
pub const fn tone_token(tone: TextTone) -> &'static str {
    match tone {
        TextTone::Primary => COLOR_WHITE_TEMPLATE,
        TextTone::Secondary => COLOR_TEXT_SECONDARY,
        TextTone::Signal => COLOR_SIGNAL,
    }
}

/// Link visual variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkVariant {
    /// Inline text link.
    Inline,
    /// Navigation link with the grid tap target.
    Nav,
    /// Brand link without underline.
    Brand,
}

impl LinkVariant {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Nav => "nav",
            Self::Brand => "brand",
        }
    }
}

/// Link props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkProps {
    /// Destination URL (validated by the element contract).
    pub href: String,
    /// Visible label (escaped by the renderer).
    pub label: String,
    /// Visual variant.
    pub variant: LinkVariant,
    /// Marks the current page with `aria-current="page"`.
    pub current: bool,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl LinkProps {
    /// Inline link with the given destination and label.
    #[must_use]
    pub fn new(href: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            href: href.into(),
            label: label.into(),
            variant: LinkVariant::Inline,
            current: false,
            node_id: None,
        }
    }
}

/// List kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    /// `<ul>`
    Unordered,
    /// `<ol>`
    Ordered,
}

/// List props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListProps {
    /// Ordered or unordered.
    pub kind: ListKind,
    /// Optional accessible name.
    pub aria_label: Option<String>,
    /// Optional live-region politeness token (`off`, `polite` or `assertive`).
    pub aria_live: Option<String>,
    /// Removes the default marker/padding (`list-style: none`).
    pub plain: bool,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
    /// List items.
    pub children: Vec<RenderNode>,
}

impl Default for ListProps {
    fn default() -> Self {
        Self {
            kind: ListKind::Unordered,
            aria_label: None,
            aria_live: None,
            plain: false,
            node_id: None,
            children: Vec::new(),
        }
    }
}

/// Input control type for [`FieldProps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputType {
    /// Free text.
    Text,
    /// Email address.
    Email,
    /// Password (never echoed in markup beyond the value attribute).
    Password,
    /// Search field.
    Search,
}

impl InputType {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Email => "email",
            Self::Password => "password",
            Self::Search => "search",
        }
    }
}

/// Form submission method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormMethod {
    /// `method="get"` (query parameters).
    Get,
    /// `method="post"` (shell form handling).
    Post,
}

impl FormMethod {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Post => "post",
        }
    }
}

/// Form field props: one label, one input, optional hint and error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldProps {
    /// DOM id of the input; also used for `<label for>` and error/hint ids.
    pub id: String,
    /// Form field name submitted by the browser.
    pub name: String,
    /// Visible label (escaped by the renderer).
    pub label: String,
    /// Input type.
    pub kind: InputType,
    /// Current value; `None` leaves the attribute off.
    pub value: Option<String>,
    /// Required field (native validation + `required` attribute).
    pub required: bool,
    /// `autocomplete` token (e.g. `email`, `current-password`).
    pub autocomplete: Option<String>,
    /// Helper text under the control (`aria-describedby`).
    pub hint: Option<String>,
    /// Validation error (`aria-invalid`, `role="alert"`, signal border).
    pub error: Option<String>,
    /// Disabled control.
    pub disabled: bool,
    /// Optional hydration root id on the field wrapper.
    pub node_id: Option<NodeId>,
}

impl FieldProps {
    /// Text field with the given id/name/label.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            label: label.into(),
            kind: InputType::Text,
            value: None,
            required: false,
            autocomplete: None,
            hint: None,
            error: None,
            disabled: false,
            node_id: None,
        }
    }
}

/// Form props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormProps {
    /// Submission URL.
    pub action: String,
    /// Submission method.
    pub method: FormMethod,
    /// Optional accessible name.
    pub aria_label: Option<String>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
    /// Form content.
    pub children: Vec<RenderNode>,
}

impl FormProps {
    /// Form with the given action, GET by default.
    #[must_use]
    pub fn new(action: impl Into<String>) -> Self {
        Self {
            action: action.into(),
            method: FormMethod::Get,
            aria_label: None,
            node_id: None,
            children: Vec::new(),
        }
    }
}

/// Hidden input props (CSRF/form tokens, route payloads).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenInputProps {
    /// Submitted name.
    pub name: String,
    /// Submitted value.
    pub value: String,
}

/// Multiline text field props: label, `<textarea>`, optional hint and error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextareaProps {
    /// DOM id of the control; also used for `<label for>` and error/hint ids.
    pub id: String,
    /// Form field name submitted by the browser.
    pub name: String,
    /// Visible label (escaped by the renderer).
    pub label: String,
    /// Current value rendered as the textarea text; `None` leaves it empty.
    pub value: Option<String>,
    /// Placeholder shown while the field is empty.
    pub placeholder: Option<String>,
    /// Visible row count (`rows` attribute).
    pub rows: u32,
    /// Maximum accepted length (`maxlength` attribute).
    pub max_length: Option<u32>,
    /// Required field (native validation + `required` attribute).
    pub required: bool,
    /// `autocomplete` token.
    pub autocomplete: Option<String>,
    /// Helper text under the control (`aria-describedby`).
    pub hint: Option<String>,
    /// Validation error (`aria-invalid`, `role="alert"`, signal border).
    pub error: Option<String>,
    /// Disabled control.
    pub disabled: bool,
    /// Optional hydration root id on the field wrapper.
    pub node_id: Option<NodeId>,
}

impl TextareaProps {
    /// Textarea with the given id/name/label and four rows.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            label: label.into(),
            value: None,
            placeholder: None,
            rows: 4,
            max_length: None,
            required: false,
            autocomplete: None,
            hint: None,
            error: None,
            disabled: false,
            node_id: None,
        }
    }
}

/// One `<option>` inside [`SelectProps`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    /// Submitted value (`value` attribute).
    pub value: String,
    /// Visible label (escaped by the renderer).
    pub label: String,
    /// Preselected option (`selected` attribute).
    pub selected: bool,
    /// Option cannot be picked (`disabled` attribute).
    pub disabled: bool,
}

impl SelectOption {
    /// Unselected, enabled option with the given value and label.
    #[must_use]
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            selected: false,
            disabled: false,
        }
    }
}

/// Select field props: label, `<select>`, options, optional hint and error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectProps {
    /// DOM id of the control; also used for `<label for>` and error/hint ids.
    pub id: String,
    /// Form field name submitted by the browser.
    pub name: String,
    /// Visible label (escaped by the renderer).
    pub label: String,
    /// Options rendered in order.
    pub options: Vec<SelectOption>,
    /// Required field (native validation + `required` attribute).
    pub required: bool,
    /// Disabled control.
    pub disabled: bool,
    /// Helper text under the control (`aria-describedby`).
    pub hint: Option<String>,
    /// Validation error (`aria-invalid`, `role="alert"`, signal border).
    pub error: Option<String>,
    /// Optional hydration root id on the field wrapper.
    pub node_id: Option<NodeId>,
}

impl SelectProps {
    /// Empty select with the given id/name/label.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            label: label.into(),
            options: Vec::new(),
            required: false,
            disabled: false,
            hint: None,
            error: None,
            node_id: None,
        }
    }
}

/// Checkbox field props: one checkbox input, its label, optional hint and error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckboxProps {
    /// DOM id of the input; also used for `<label for>` and error/hint ids.
    pub id: String,
    /// Form field name submitted by the browser.
    pub name: String,
    /// Visible label (escaped by the renderer).
    pub label: String,
    /// Submitted value; `None` leaves the attribute off.
    pub value: Option<String>,
    /// Checked state (`checked` attribute).
    pub checked: bool,
    /// Required field (native validation + `required` attribute).
    pub required: bool,
    /// Disabled control.
    pub disabled: bool,
    /// Helper text under the control (`aria-describedby`).
    pub hint: Option<String>,
    /// Validation error (`aria-invalid`, `role="alert"`, signal outline).
    pub error: Option<String>,
    /// Optional hydration root id on the field wrapper.
    pub node_id: Option<NodeId>,
}

impl CheckboxProps {
    /// Unchecked checkbox with the given id/name/label.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            label: label.into(),
            value: None,
            checked: false,
            required: false,
            disabled: false,
            hint: None,
            error: None,
            node_id: None,
        }
    }
}

/// Field ids become `<label for>` targets and `aria-describedby` references,
/// so they must stay a single HTML-safe identifier.
#[must_use]
pub fn valid_field_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

/// Builds a link.
///
/// # Errors
///
/// Returns [`ComponentError`] when the element contract rejects the href or a
/// static class (static classes are valid by construction).
pub fn link(props: &LinkProps) -> Result<Element, ComponentError> {
    let mut element = Element::new(Tag::Anchor).class("flora-ui-link")?;
    if props.variant != LinkVariant::Inline {
        element = element.class(format!("flora-ui-link--{}", props.variant.modifier()))?;
    }
    element = element
        .attr("href", props.href.as_str())?
        .text(props.label.clone());
    if props.current {
        element = element.attr("aria-current", "page")?;
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Builds an ordered or unordered list.
///
/// # Errors
///
/// Returns [`ComponentError`] when the element contract rejects a class, the
/// optional accessible name or the live-region attribute.
pub fn list(props: &ListProps) -> Result<Element, ComponentError> {
    let tag = match props.kind {
        ListKind::Unordered => Tag::List,
        ListKind::Ordered => Tag::OrderedList,
    };
    let mut element = Element::new(tag).class("flora-ui-list")?;
    if props.plain {
        element = element.class("flora-ui-list--plain")?;
    }
    if let Some(label) = &props.aria_label {
        element = element.attr("aria-label", label.as_str())?;
    }
    // A blank politeness token carries no meaning, so it is skipped like an
    // absent value; `aria_label` likewise has no emptiness gate of its own.
    if let Some(live) = &props.aria_live {
        let live = live.trim();
        if !live.is_empty() {
            element = element.attr("aria-live", live)?;
        }
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    for child in &props.children {
        element = element.child(child.clone());
    }
    Ok(element)
}

/// Builds one list item.
///
/// # Errors
///
/// Returns [`ComponentError`] when the element contract rejects a class.
pub fn list_item(children: Vec<RenderNode>) -> Result<Element, ComponentError> {
    let mut element = Element::new(Tag::ListItem).class("flora-ui-list-item")?;
    for child in children {
        element = element.child(child);
    }
    Ok(element)
}

/// Builds a button.
///
/// # Errors
///
/// Returns [`ComponentError`] when the element contract rejects a class or
/// attribute (static class names are valid by construction).
pub fn button(props: &ButtonProps) -> Result<Element, ComponentError> {
    let mut element = Element::new(Tag::Button)
        .class("flora-ui-button")?
        .class(format!("flora-ui-button--{}", props.variant.modifier()))?
        .attr("type", props.button_type.as_str())?;
    if props.disabled {
        element = element
            .attr("disabled", "")?
            .attr("aria-disabled", "true")?;
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element.text(props.label.clone()))
}

/// Builds text.
///
/// # Errors
///
/// Returns [`ComponentError`] when the element contract rejects a class.
pub fn text(props: &TextProps) -> Result<Element, ComponentError> {
    let tag = match props.heading {
        None => Tag::Paragraph,
        Some(Heading::H1) => Tag::Heading1,
        Some(Heading::H2) => Tag::Heading2,
        Some(Heading::H3) => Tag::Heading3,
    };
    let modifier = props.tone.modifier();
    Ok(Element::new(tag)
        .class("flora-ui-text")?
        .class(format!("flora-ui-text--{modifier}"))?
        .text(props.content.clone()))
}

/// Builds a card.
///
/// # Errors
///
/// Returns [`ComponentError`] when the element contract rejects a class.
pub fn card(props: &CardProps) -> Result<Element, ComponentError> {
    let mut element = Element::new(Tag::Section).class("flora-ui-card")?;
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    for child in &props.children {
        element = element.child(child.clone());
    }
    Ok(element)
}

/// Builds a stack.
///
/// # Errors
///
/// Returns [`ComponentError`] when the element contract rejects a class.
pub fn stack(props: &StackProps) -> Result<Element, ComponentError> {
    let mut element = Element::new(Tag::Div).class("flora-ui-stack")?;
    if props.direction == StackDirection::Horizontal {
        element = element.class("flora-ui-stack--horizontal")?;
    }
    match props.gap {
        StackGap::None => {}
        StackGap::Fine => element = element.class("flora-ui-stack--gap-fine")?,
        StackGap::Grid => element = element.class("flora-ui-stack--gap-grid")?,
    }
    for child in &props.children {
        element = element.child(child.clone());
    }
    Ok(element)
}

/// Badge tones mapped to generated design tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    /// Muted secondary text.
    Neutral,
    /// Accent-coloured count.
    Accent,
    /// Signal-coloured status.
    Signal,
}

impl BadgeTone {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Accent => "accent",
            Self::Signal => "signal",
        }
    }
}

/// Badge props: either a short text label or an unlabeled status dot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadgeProps {
    /// Visible text; empty for a dot badge.
    pub label: String,
    /// Colour tone.
    pub tone: BadgeTone,
    /// Renders a status dot instead of text (`aria-label` becomes mandatory).
    pub dot: bool,
    /// Accessible name; required by the dot badge.
    pub aria_label: Option<String>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl BadgeProps {
    /// Neutral text badge with the given label.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            tone: BadgeTone::Neutral,
            dot: false,
            aria_label: None,
            node_id: None,
        }
    }
}

/// Avatar diameter taken from the grid quantum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvatarSize {
    /// Two primary cells.
    Small,
    /// Three primary cells (default).
    Medium,
    /// Four primary cells.
    Large,
}

impl AvatarSize {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }
}

/// Avatar props: an image, or initials when the image is absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvatarProps {
    /// Human readable name; becomes the accessible name of the root.
    pub display_name: String,
    /// Image source; blank or absent falls back to initials.
    pub image_url: Option<String>,
    /// Initials shown when no image is available.
    pub initials: Option<String>,
    /// Diameter.
    pub size: AvatarSize,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl AvatarProps {
    /// Medium avatar with initials fallback left unset.
    #[must_use]
    pub fn new(display_name: impl Into<String>) -> Self {
        Self {
            display_name: display_name.into(),
            image_url: None,
            initials: None,
            size: AvatarSize::Medium,
            node_id: None,
        }
    }
}

/// Skeleton silhouette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkeletonShape {
    /// One text line.
    Line,
    /// Multi-line block.
    Block,
    /// Round avatar placeholder.
    Circle,
}

impl SkeletonShape {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Block => "block",
            Self::Circle => "circle",
        }
    }
}

/// Skeleton props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkeletonProps {
    /// Silhouette.
    pub shape: SkeletonShape,
    /// Extra layout class from the host page; ignored when empty.
    pub class: String,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl SkeletonProps {
    /// Skeleton of the given shape without an extra class.
    #[must_use]
    pub fn new(shape: SkeletonShape) -> Self {
        Self {
            shape,
            class: String::new(),
            node_id: None,
        }
    }
}

/// Builds a badge: a text count/status or an unlabeled status dot.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidBadge`] when a dot badge carries text,
/// lacks an accessible name, or a text badge has an empty label.
/// Returns [`ComponentError::Render`] when an attribute is rejected by the
/// element contract.
pub fn badge(props: &BadgeProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if props.dot {
        if !label.is_empty() {
            return Err(ComponentError::InvalidBadge(
                "dot badge must not carry text".to_string(),
            ));
        }
        if !props
            .aria_label
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return Err(ComponentError::InvalidBadge(
                "dot badge requires an aria-label".to_string(),
            ));
        }
    } else if label.is_empty() {
        return Err(ComponentError::InvalidBadge(
            "badge requires a label".to_string(),
        ));
    }

    let mut element = Element::new(Tag::Span)
        .class("flora-ui-badge")?
        .class(format!("flora-ui-badge--{}", props.tone.modifier()))?;
    if props.dot {
        element = element.class("flora-ui-badge--dot")?;
    }
    if let Some(aria_label) = &props.aria_label
        && !aria_label.trim().is_empty()
    {
        element = element.attr("aria-label", aria_label.as_str())?;
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    if !props.dot {
        element = element.text(props.label.clone());
    }
    Ok(element)
}

/// Builds an avatar: the image inside a labeled root, or initials fallback.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidAvatar`] when the display name is blank or
/// the initials fallback is blank while no image is set. Returns
/// [`ComponentError::Render`] when an attribute is rejected by the element
/// contract.
pub fn avatar(props: &AvatarProps) -> Result<Element, ComponentError> {
    let display_name = props.display_name.trim();
    if display_name.is_empty() {
        return Err(ComponentError::InvalidAvatar(
            "display name is required".to_string(),
        ));
    }

    let mut element = Element::new(Tag::Span)
        .class("flora-ui-avatar")?
        .class(format!("flora-ui-avatar--{}", props.size.modifier()))?
        .attr("role", "img")?
        .attr("aria-label", display_name)?;

    let image_url = props
        .image_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(src) = image_url {
        let image = Element::new(Tag::Image)
            .class("flora-ui-avatar__image")?
            .attr("src", src)?
            .attr("alt", "")?;
        element = element.child(image);
    } else {
        let initials = props
            .initials
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                ComponentError::InvalidAvatar(
                    "initials are required when the image is absent".to_string(),
                )
            })?;
        let fallback = Element::new(Tag::Span)
            .class("flora-ui-avatar__initials")?
            .attr("aria-hidden", "true")?
            .text(initials);
        element = element.child(fallback);
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Builds a decorative loading skeleton.
///
/// # Errors
///
/// Returns [`ComponentError::Render`] when the extra class is malformed.
pub fn skeleton(props: &SkeletonProps) -> Result<Element, ComponentError> {
    let mut element = Element::new(Tag::Span)
        .class("flora-ui-skeleton")?
        .class(format!("flora-ui-skeleton--{}", props.shape.modifier()))?
        .attr("aria-hidden", "true")?;
    if !props.class.is_empty() {
        element = element.class(props.class.clone())?;
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Divider axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DividerOrientation {
    /// Full-width separator between stacked content.
    Horizontal,
    /// Stretched separator between inline content.
    Vertical,
}

impl DividerOrientation {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }
}

/// Divider props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividerProps {
    /// Separator axis.
    pub orientation: DividerOrientation,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl DividerProps {
    /// Divider with the given orientation.
    #[must_use]
    pub fn new(orientation: DividerOrientation) -> Self {
        Self {
            orientation,
            node_id: None,
        }
    }
}

/// Spinner diameter taken from the spacing scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpinnerSize {
    /// `18px` ring.
    Small,
    /// `24px` ring (default).
    Medium,
    /// `36px` ring.
    Large,
}

impl SpinnerSize {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Small => "sm",
            Self::Medium => "md",
            Self::Large => "lg",
        }
    }
}

/// Spinner props: the accessible label is mandatory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpinnerProps {
    /// Accessible name (`aria-label`); must not be blank.
    pub label: String,
    /// Ring diameter.
    pub size: SpinnerSize,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl SpinnerProps {
    /// Medium spinner with the given accessible label.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            size: SpinnerSize::Medium,
            node_id: None,
        }
    }
}

/// Empty state props: a title and an optional description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyStateProps {
    /// Headline rendered as `<h2>`; must not be blank.
    pub title: String,
    /// Supporting text; blank or absent omits the paragraph.
    pub description: Option<String>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl EmptyStateProps {
    /// Empty state with the given title and no description.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: None,
            node_id: None,
        }
    }
}

/// Chip tones mapped to generated design tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipTone {
    /// Muted surface chip.
    Neutral,
    /// Accent-filled chip.
    Accent,
}

impl ChipTone {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Accent => "accent",
        }
    }
}

/// Chip props.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipProps {
    /// Visible label; must not be blank.
    pub label: String,
    /// Colour tone.
    pub tone: ChipTone,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl ChipProps {
    /// Neutral chip with the given label.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            tone: ChipTone::Neutral,
            node_id: None,
        }
    }
}

/// Builds a separator line without text or children.
///
/// # Errors
///
/// Returns [`ComponentError::Render`] when a class or attribute is rejected by
/// the element contract (static values are valid by construction).
pub fn divider(props: &DividerProps) -> Result<Element, ComponentError> {
    let modifier = props.orientation.modifier();
    let mut element = Element::new(Tag::Div)
        .class("flora-ui-divider")?
        .class(format!("flora-ui-divider--{modifier}"))?
        .attr("role", "separator")?
        .attr("aria-orientation", modifier)?;
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Builds a loading spinner with a required accessible label.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidSpinner`] for a blank label, or
/// [`ComponentError::Render`] when a class or attribute is rejected by the
/// element contract.
pub fn spinner(props: &SpinnerProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidSpinner(
            "label is required".to_string(),
        ));
    }
    let ring = Element::new(Tag::Span)
        .class("flora-ui-spinner__ring")?
        .attr("aria-hidden", "true")?;
    let mut element = Element::new(Tag::Span)
        .class("flora-ui-spinner")?
        .class(format!("flora-ui-spinner--{}", props.size.modifier()))?
        .attr("role", "status")?
        .attr("aria-label", label)?
        .child(ring);
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Builds an empty state: a title and an optional description paragraph.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidEmptyState`] for a blank title, or
/// [`ComponentError::Render`] when a class is rejected by the element contract.
pub fn empty_state(props: &EmptyStateProps) -> Result<Element, ComponentError> {
    let title = props.title.trim();
    if title.is_empty() {
        return Err(ComponentError::InvalidEmptyState(
            "title is required".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Section)
        .class("flora-ui-empty-state")?
        .child(
            Element::new(Tag::Heading2)
                .class("flora-ui-empty-state__title")?
                .text(title),
        );
    let description = props
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(description) = description {
        element = element.child(
            Element::new(Tag::Paragraph)
                .class("flora-ui-empty-state__description")?
                .text(description),
        );
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Builds a short label chip.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidChip`] for a blank label, or
/// [`ComponentError::Render`] when a class is rejected by the element contract.
pub fn chip(props: &ChipProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidChip("label is required".to_string()));
    }
    let mut element = Element::new(Tag::Span)
        .class("flora-ui-chip")?
        .class(format!("flora-ui-chip--{}", props.tone.modifier()))?;
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element.text(label))
}

/// Alert tones mapped to border tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertTone {
    /// Neutral information (`role="status"`).
    Info,
    /// Successful outcome (`role="status"`).
    Success,
    /// Non-blocking warning (`role="alert"`).
    Warning,
    /// Blocking error (`role="alert"`).
    Error,
}

impl AlertTone {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// Alert props: one message with an optional title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertProps {
    /// Tone; selects the border token and the live role.
    pub tone: AlertTone,
    /// Optional headline rendered before the message; blank omits it.
    pub title: Option<String>,
    /// Message text; must not be blank.
    pub message: String,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl AlertProps {
    /// Informational alert without a title.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            tone: AlertTone::Info,
            title: None,
            message: message.into(),
            node_id: None,
        }
    }
}

/// One previous/next link inside [`PaginationProps`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginationLink {
    /// Destination URL.
    pub href: String,
    /// Visible label; also the link accessible name.
    pub label: String,
    /// Optional hydration id for the anchor.
    pub node_id: Option<NodeId>,
}

impl PaginationLink {
    /// Link with the given destination and label.
    #[must_use]
    pub fn new(href: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            href: href.into(),
            label: label.into(),
            node_id: None,
        }
    }

    /// Link carrying the given hydration id.
    #[must_use]
    pub fn with_node_id(mut self, node_id: NodeId) -> Self {
        self.node_id = Some(node_id);
        self
    }
}

/// Pagination props: an accessible name and at least one link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginationProps {
    /// Accessible name of the `<nav>`.
    pub label: String,
    /// Link to the previous page.
    pub previous: Option<PaginationLink>,
    /// Link to the next page.
    pub next: Option<PaginationLink>,
    /// Optional page status text between the links; blank is omitted.
    pub status: Option<String>,
    /// Extra layout class from the host page; ignored when empty.
    pub class: String,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl PaginationProps {
    /// Pagination without links; at least one must be added before rendering.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            previous: None,
            next: None,
            status: None,
            class: String::new(),
            node_id: None,
        }
    }
}

/// Stat props: one value and its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatProps {
    /// Displayed value; must not be blank.
    pub value: String,
    /// Caption under the value; must not be blank.
    pub label: String,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl StatProps {
    /// Stat with the given value and label.
    #[must_use]
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            node_id: None,
        }
    }
}

/// Builds an alert with a tone-dependent live role.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidAlert`] for a blank message, or
/// [`ComponentError::Render`] when a class or attribute is rejected by the
/// element contract.
pub fn alert(props: &AlertProps) -> Result<Element, ComponentError> {
    let message = props.message.trim();
    if message.is_empty() {
        return Err(ComponentError::InvalidAlert(
            "message is required".to_string(),
        ));
    }
    let role = match props.tone {
        AlertTone::Warning | AlertTone::Error => "alert",
        AlertTone::Info | AlertTone::Success => "status",
    };
    let mut element = Element::new(Tag::Div)
        .class("flora-ui-alert")?
        .class(format!("flora-ui-alert--{}", props.tone.modifier()))?
        .attr("role", role)?;
    let title = props
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(title) = title {
        element = element.child(
            Element::new(Tag::Paragraph)
                .class("flora-ui-alert__title")?
                .text(title),
        );
    }
    element = element.child(
        Element::new(Tag::Paragraph)
            .class("flora-ui-alert__message")?
            .text(message),
    );
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Previous/next anchor with `rel` and trimmed fields.
fn pagination_anchor(link: &PaginationLink, rel: &'static str) -> Result<Element, ComponentError> {
    let href = link.href.trim();
    let label = link.label.trim();
    if href.is_empty() || label.is_empty() {
        return Err(ComponentError::InvalidPagination(
            "link href and label are required".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Anchor)
        .class("flora-ui-pagination__link")?
        .attr("rel", rel)?
        .attr("href", href)?
        .text(label);
    if let Some(node_id) = link.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Builds a pagination nav with optional previous and next links.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidPagination`] for a blank label, no links,
/// or a link with a blank href/label. Returns [`ComponentError::Render`] when a
/// class or attribute is rejected by the element contract.
pub fn pagination(props: &PaginationProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidPagination(
            "label is required".to_string(),
        ));
    }
    if props.previous.is_none() && props.next.is_none() {
        return Err(ComponentError::InvalidPagination(
            "at least one link is required".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Nav)
        .class("flora-ui-pagination")?
        .attr("aria-label", label)?;
    if !props.class.is_empty() {
        element = element.class(props.class.clone())?;
    }
    if let Some(previous) = &props.previous {
        element = element.child(pagination_anchor(previous, "prev")?);
    }
    let status = props
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(status) = status {
        element = element.child(
            Element::new(Tag::Span)
                .class("flora-ui-pagination__status")?
                .text(status),
        );
    }
    if let Some(next) = &props.next {
        element = element.child(pagination_anchor(next, "next")?);
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Builds a stat: a value above its label.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidStat`] for a blank value or label, or
/// [`ComponentError::Render`] when a class is rejected by the element contract.
pub fn stat(props: &StatProps) -> Result<Element, ComponentError> {
    let value = props.value.trim();
    let label = props.label.trim();
    if value.is_empty() || label.is_empty() {
        return Err(ComponentError::InvalidStat(
            "value and label are required".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Div)
        .class("flora-ui-stat")?
        .child(
            Element::new(Tag::Span)
                .class("flora-ui-stat__value")?
                .text(value),
        )
        .child(
            Element::new(Tag::Span)
                .class("flora-ui-stat__label")?
                .text(label),
        );
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// One table column header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableColumn {
    /// Visible header label; must not be blank.
    pub label: String,
}

impl TableColumn {
    /// Column with the given header label.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

/// One table body row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// Cells rendered in column order; the count must match the columns.
    pub cells: Vec<String>,
}

impl TableRow {
    /// Row with the given cells.
    #[must_use]
    pub fn new(cells: Vec<String>) -> Self {
        Self { cells }
    }
}

/// Table props: a caption, column headers and body rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableProps {
    /// Caption rendered as `<caption>`; must not be blank.
    pub caption: String,
    /// Column headers; at least one is required.
    pub columns: Vec<TableColumn>,
    /// Body rows; each row must match the column count.
    pub rows: Vec<TableRow>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl TableProps {
    /// Table with the given caption and no columns or rows.
    #[must_use]
    pub fn new(caption: impl Into<String>) -> Self {
        Self {
            caption: caption.into(),
            columns: Vec::new(),
            rows: Vec::new(),
            node_id: None,
        }
    }
}

/// Builds a table with a caption, column headers and body rows.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidTable`] for a blank caption, no columns, a
/// blank column label, or a row whose cell count does not match the columns.
/// Returns [`ComponentError::Render`] when a class or attribute is rejected by
/// the element contract.
pub fn table(props: &TableProps) -> Result<Element, ComponentError> {
    let caption = props.caption.trim();
    if caption.is_empty() {
        return Err(ComponentError::InvalidTable(
            "caption is required".to_string(),
        ));
    }
    if props.columns.is_empty() {
        return Err(ComponentError::InvalidTable(
            "columns are required".to_string(),
        ));
    }
    let mut head_row = Element::new(Tag::TableRow);
    for column in &props.columns {
        let label = column.label.trim();
        if label.is_empty() {
            return Err(ComponentError::InvalidTable(
                "column label is required".to_string(),
            ));
        }
        head_row = head_row.child(
            Element::new(Tag::TableHeader)
                .class("flora-ui-table__head")?
                .attr("scope", "col")?
                .text(label),
        );
    }
    let mut body = Element::new(Tag::TableBody);
    for row in &props.rows {
        if row.cells.len() != props.columns.len() {
            return Err(ComponentError::InvalidTable(
                "row cell count mismatch".to_string(),
            ));
        }
        let mut row_element = Element::new(Tag::TableRow);
        for cell in &row.cells {
            row_element = row_element.child(
                Element::new(Tag::TableCell)
                    .class("flora-ui-table__cell")?
                    .text(cell.clone()),
            );
        }
        body = body.child(row_element);
    }
    let mut element = Element::new(Tag::Table)
        .class("flora-ui-table")?
        .child(
            Element::new(Tag::Caption)
                .class("flora-ui-table__caption")?
                .text(caption),
        )
        .child(Element::new(Tag::TableHead).child(head_row))
        .child(body);
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// One breadcrumb entry: a link or the current page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbItem {
    /// Destination URL; `None` marks the current page (last item only).
    pub href: Option<String>,
    /// Visible label; must not be blank.
    pub label: String,
}

impl BreadcrumbItem {
    /// Link entry with the given destination and label.
    #[must_use]
    pub fn link(href: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            href: Some(href.into()),
            label: label.into(),
        }
    }

    /// Current-page entry without a destination.
    #[must_use]
    pub fn current(label: impl Into<String>) -> Self {
        Self {
            href: None,
            label: label.into(),
        }
    }
}

/// Breadcrumbs props: an accessible name and at least one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbsProps {
    /// Accessible name of the `<nav>`.
    pub label: String,
    /// Entries rendered in order; the last one may be the current page.
    pub items: Vec<BreadcrumbItem>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl BreadcrumbsProps {
    /// Breadcrumbs without items; at least one must be added before rendering.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            items: Vec::new(),
            node_id: None,
        }
    }
}

/// Builds a breadcrumbs nav with links and an optional current-page entry.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidBreadcrumbs`] for a blank nav label, no
/// items, a blank item label, or a non-last item without a destination. Returns
/// [`ComponentError::Render`] when a class or attribute is rejected by the
/// element contract.
pub fn breadcrumbs(props: &BreadcrumbsProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidBreadcrumbs(
            "label is required".to_string(),
        ));
    }
    if props.items.is_empty() {
        return Err(ComponentError::InvalidBreadcrumbs(
            "at least one item is required".to_string(),
        ));
    }
    let last_index = props.items.len() - 1;
    let mut list = Element::new(Tag::OrderedList).class("flora-ui-breadcrumbs__list")?;
    for (index, item) in props.items.iter().enumerate() {
        let item_label = item.label.trim();
        if item_label.is_empty() {
            return Err(ComponentError::InvalidBreadcrumbs(
                "item label is required".to_string(),
            ));
        }
        let entry = match item.href.as_deref() {
            Some(href) => Element::new(Tag::Anchor)
                .class("flora-ui-breadcrumbs__link")?
                .attr("href", href.trim())?
                .text(item_label),
            None => {
                if index != last_index {
                    return Err(ComponentError::InvalidBreadcrumbs(
                        "only the last item may be current".to_string(),
                    ));
                }
                Element::new(Tag::Span)
                    .class("flora-ui-breadcrumbs__current")?
                    .attr("aria-current", "page")?
                    .text(item_label)
            }
        };
        list = list.child(
            Element::new(Tag::ListItem)
                .class("flora-ui-breadcrumbs__item")?
                .child(entry),
        );
    }
    let mut element = Element::new(Tag::Nav)
        .class("flora-ui-breadcrumbs")?
        .attr("aria-label", label)?
        .child(list);
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Progress props: an accessible label and an optional determinate value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressProps {
    /// Accessible name (`aria-label`); must not be blank.
    pub label: String,
    /// Completion percentage; `None` renders the native indeterminate state.
    pub value: Option<u8>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl ProgressProps {
    /// Indeterminate progress with the given accessible label.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: None,
            node_id: None,
        }
    }
}

/// Builds a native progress bar, determinate when `value` is set.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidProgress`] for a blank label or a value
/// above 100, or [`ComponentError::Render`] when a class or attribute is
/// rejected by the element contract.
pub fn progress(props: &ProgressProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidProgress(
            "label is required".to_string(),
        ));
    }
    if let Some(value) = props.value
        && value > 100
    {
        return Err(ComponentError::InvalidProgress(
            "value must be at most 100".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Progress)
        .class("flora-ui-progress")?
        .attr("aria-label", label)?;
    if let Some(value) = props.value {
        element = element
            .attr("value", value.to_string())?
            .attr("max", "100")?
            .text(format!("{value}%"));
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// One tab inside [`TabsProps`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabItem {
    /// Tab id; becomes the button `id` and must be a safe HTML identifier.
    pub id: String,
    /// Visible button label; must not be blank.
    pub label: String,
    /// Optional id of the panel this tab controls.
    pub controls: Option<String>,
}

impl TabItem {
    /// Tab with the given id and label.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            controls: None,
        }
    }

    /// Tab that declares the id of its controlled panel.
    #[must_use]
    pub fn with_controls(mut self, controls: impl Into<String>) -> Self {
        self.controls = Some(controls.into());
        self
    }
}

/// Tabs props: an accessible name, at least one tab and the active index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabsProps {
    /// Accessible name of the `role="tablist"` row.
    pub label: String,
    /// Tabs rendered in order.
    pub items: Vec<TabItem>,
    /// Index of the active tab.
    pub active: usize,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl TabsProps {
    /// Tabs with the given accessible name, items and active index.
    #[must_use]
    pub fn new(label: impl Into<String>, items: Vec<TabItem>, active: usize) -> Self {
        Self {
            label: label.into(),
            items,
            active,
            node_id: None,
        }
    }
}

/// Builds a tab list with `role="tab"` buttons.
///
/// The behaviour layer owns roving tabindex and panel switching, so this spec
/// deliberately emits no `tabindex`.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidTabs`] for a blank label, no items, an
/// out-of-range active index, a tab id that is not a safe HTML identifier, a
/// blank tab label, duplicate tab ids, or a blank/malformed `controls` id.
/// Returns [`ComponentError::Render`] when a class or attribute is rejected by
/// the element contract.
pub fn tabs(props: &TabsProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidTabs("label is required".to_string()));
    }
    if props.items.is_empty() {
        return Err(ComponentError::InvalidTabs(
            "at least one item is required".to_string(),
        ));
    }
    if props.active >= props.items.len() {
        return Err(ComponentError::InvalidTabs(
            "active index is out of range".to_string(),
        ));
    }
    let mut seen_ids: Vec<&str> = Vec::with_capacity(props.items.len());
    let mut list = Element::new(Tag::Div)
        .class("flora-ui-tabs__list")?
        .attr("role", "tablist")?
        .attr("aria-label", label)?;
    for (index, item) in props.items.iter().enumerate() {
        let id = item.id.trim();
        if !valid_field_identifier(id) {
            return Err(ComponentError::InvalidTabs(
                "tab id must be a safe HTML identifier".to_string(),
            ));
        }
        let item_label = item.label.trim();
        if item_label.is_empty() {
            return Err(ComponentError::InvalidTabs(
                "tab label is required".to_string(),
            ));
        }
        if seen_ids.contains(&id) {
            return Err(ComponentError::InvalidTabs(
                "tab ids must be unique".to_string(),
            ));
        }
        seen_ids.push(id);
        let mut tab = Element::new(Tag::Button)
            .class("flora-ui-tabs__tab")?
            .attr("type", "button")?
            .attr("role", "tab")?
            .attr("id", id)?
            .attr(
                "aria-selected",
                if index == props.active {
                    "true"
                } else {
                    "false"
                },
            )?;
        if index == props.active {
            tab = tab.class("flora-ui-tabs__tab--active")?;
        }
        if let Some(controls) = item.controls.as_deref() {
            let controls = controls.trim();
            if controls.is_empty() || !valid_field_identifier(controls) {
                return Err(ComponentError::InvalidTabs(
                    "tab controls must be a safe HTML identifier".to_string(),
                ));
            }
            tab = tab.attr("aria-controls", controls)?;
        }
        list = list.child(tab.text(item_label));
    }
    let mut element = Element::new(Tag::Div).class("flora-ui-tabs")?.child(list);
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Tooltip props: a safe id and the visible text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooltipProps {
    /// Tooltip id referenced by `aria-describedby`; must be a safe identifier.
    pub id: String,
    /// Visible tooltip text; must not be blank.
    pub text: String,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl TooltipProps {
    /// Tooltip with the given id and text.
    #[must_use]
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            node_id: None,
        }
    }
}

/// Builds a `role="tooltip"` span.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidTooltip`] for an id that is not a safe HTML
/// identifier or blank text, or [`ComponentError::Render`] when a class or
/// attribute is rejected by the element contract.
pub fn tooltip(props: &TooltipProps) -> Result<Element, ComponentError> {
    let id = props.id.trim();
    if !valid_field_identifier(id) {
        return Err(ComponentError::InvalidTooltip(
            "id must be a safe HTML identifier".to_string(),
        ));
    }
    let text = props.text.trim();
    if text.is_empty() {
        return Err(ComponentError::InvalidTooltip(
            "text is required".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Span)
        .class("flora-ui-tooltip")?
        .attr("role", "tooltip")?
        .attr("id", id)?
        .text(text);
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Validates the `id`/`name` pair shared by all form controls.
fn validate_field_identifiers(id: &str, name: &str) -> Result<(), ComponentError> {
    for value in [id, name] {
        if !valid_field_identifier(value) {
            return Err(ComponentError::InvalidFieldIdentifier(value.to_string()));
        }
    }
    Ok(())
}

/// Space-joined `aria-describedby` ids for the hint and error paragraphs.
fn control_described_by(id: &str, hint: &Option<String>, error: &Option<String>) -> Option<String> {
    let mut ids = Vec::new();
    if hint.is_some() {
        ids.push(format!("{id}-hint"));
    }
    if error.is_some() {
        ids.push(format!("{id}-error"));
    }
    (!ids.is_empty()).then(|| ids.join(" "))
}

/// Hint paragraph, or nothing.
fn hint_element(id: &str, hint: &Option<String>) -> Result<Option<Element>, ComponentError> {
    hint.as_ref()
        .map(|text| {
            Ok(Element::new(Tag::Paragraph)
                .class("flora-ui-field__hint")?
                .attr("id", format!("{id}-hint"))?
                .text(text.clone()))
        })
        .transpose()
}

/// Error paragraph (`role="alert"`), or nothing.
fn error_element(id: &str, error: &Option<String>) -> Result<Option<Element>, ComponentError> {
    error
        .as_ref()
        .map(|text| {
            Ok(Element::new(Tag::Paragraph)
                .class("flora-ui-field__error")?
                .attr("id", format!("{id}-error"))?
                .attr("role", "alert")?
                .text(text.clone()))
        })
        .transpose()
}

/// `div.flora-ui-field` wrapper with the optional hydration root.
fn field_wrapper(
    node_id: Option<NodeId>,
    parts: impl IntoIterator<Item = Element>,
) -> Result<Element, ComponentError> {
    let mut wrapper = Element::new(Tag::Div).class("flora-ui-field")?;
    for part in parts {
        wrapper = wrapper.child(part);
    }
    if let Some(node_id) = node_id {
        wrapper = wrapper.hydration_root(node_id);
    }
    Ok(wrapper)
}

/// Label bound to the control `id`.
fn field_label(id: &str, label: &str) -> Result<Element, ComponentError> {
    Ok(Element::new(Tag::Label)
        .class("flora-ui-field__label")?
        .attr("for", id)?
        .text(label))
}

/// Builds one form field: label, input, optional hint and error.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidFieldIdentifier`] when `id`/`name` is not a
/// safe HTML identifier, or [`ComponentError::Render`] when an attribute is
/// rejected by the element contract.
pub fn field(props: &FieldProps) -> Result<Element, ComponentError> {
    validate_field_identifiers(&props.id, &props.name)?;
    let described_by = control_described_by(&props.id, &props.hint, &props.error);

    let mut input = Element::new(Tag::Input)
        .class("flora-ui-input")?
        .attr("id", props.id.as_str())?
        .attr("name", props.name.as_str())?
        .attr("type", props.kind.as_str())?;
    if props.error.is_some() {
        input = input.class("flora-ui-input--invalid")?;
        input = input.attr("aria-invalid", "true")?;
    }
    if let Some(described_by) = described_by {
        input = input.attr("aria-describedby", described_by)?;
    }
    if let Some(value) = &props.value {
        input = input.attr("value", value.as_str())?;
    }
    if let Some(autocomplete) = &props.autocomplete {
        input = input.attr("autocomplete", autocomplete.as_str())?;
    }
    if props.required {
        input = input.attr("required", "")?;
    }
    if props.disabled {
        input = input.attr("disabled", "")?;
    }

    let mut parts = vec![field_label(&props.id, &props.label)?, input];
    parts.extend(hint_element(&props.id, &props.hint)?);
    parts.extend(error_element(&props.id, &props.error)?);
    field_wrapper(props.node_id, parts)
}

/// Builds a multiline text field.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidFieldIdentifier`] when `id`/`name` is not a
/// safe HTML identifier, or [`ComponentError::Render`] for a rejected attribute.
pub fn textarea(props: &TextareaProps) -> Result<Element, ComponentError> {
    validate_field_identifiers(&props.id, &props.name)?;
    let described_by = control_described_by(&props.id, &props.hint, &props.error);

    let mut control = Element::new(Tag::Textarea)
        .class("flora-ui-input")?
        .class("flora-ui-textarea")?
        .attr("id", props.id.as_str())?
        .attr("name", props.name.as_str())?
        .attr("rows", props.rows.to_string())?;
    if props.error.is_some() {
        control = control.class("flora-ui-input--invalid")?;
        control = control.attr("aria-invalid", "true")?;
    }
    if let Some(described_by) = described_by {
        control = control.attr("aria-describedby", described_by)?;
    }
    if props.required {
        control = control.attr("required", "")?;
    }
    if props.disabled {
        control = control.attr("disabled", "")?;
    }
    if let Some(autocomplete) = &props.autocomplete {
        control = control.attr("autocomplete", autocomplete.as_str())?;
    }
    if let Some(placeholder) = &props.placeholder {
        control = control.attr("placeholder", placeholder.as_str())?;
    }
    if let Some(max_length) = props.max_length {
        control = control.attr("maxlength", max_length.to_string())?;
    }
    if let Some(value) = &props.value {
        control = control.text(value.clone());
    }

    let mut parts = vec![field_label(&props.id, &props.label)?, control];
    parts.extend(hint_element(&props.id, &props.hint)?);
    parts.extend(error_element(&props.id, &props.error)?);
    field_wrapper(props.node_id, parts)
}

/// Builds a select with native `<option>` children.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidFieldIdentifier`] when `id`/`name` is not a
/// safe HTML identifier, or [`ComponentError::Render`] for a rejected attribute.
pub fn select(props: &SelectProps) -> Result<Element, ComponentError> {
    validate_field_identifiers(&props.id, &props.name)?;
    let described_by = control_described_by(&props.id, &props.hint, &props.error);

    let mut control = Element::new(Tag::Select)
        .class("flora-ui-input")?
        .class("flora-ui-select")?
        .attr("id", props.id.as_str())?
        .attr("name", props.name.as_str())?;
    if props.error.is_some() {
        control = control.class("flora-ui-input--invalid")?;
        control = control.attr("aria-invalid", "true")?;
    }
    if let Some(described_by) = described_by {
        control = control.attr("aria-describedby", described_by)?;
    }
    if props.required {
        control = control.attr("required", "")?;
    }
    if props.disabled {
        control = control.attr("disabled", "")?;
    }
    for option in &props.options {
        let mut element = Element::new(Tag::Option).attr("value", option.value.as_str())?;
        if option.selected {
            element = element.attr("selected", "")?;
        }
        if option.disabled {
            element = element.attr("disabled", "")?;
        }
        control = control.child(element.text(option.label.clone()));
    }

    let mut parts = vec![field_label(&props.id, &props.label)?, control];
    parts.extend(hint_element(&props.id, &props.hint)?);
    parts.extend(error_element(&props.id, &props.error)?);
    field_wrapper(props.node_id, parts)
}

/// Builds a checkbox row: native checkbox input plus its label.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidFieldIdentifier`] when `id`/`name` is not a
/// safe HTML identifier, or [`ComponentError::Render`] for a rejected attribute.
pub fn checkbox(props: &CheckboxProps) -> Result<Element, ComponentError> {
    validate_field_identifiers(&props.id, &props.name)?;
    let described_by = control_described_by(&props.id, &props.hint, &props.error);

    let mut input = Element::new(Tag::Input)
        .class("flora-ui-checkbox")?
        .attr("type", "checkbox")?
        .attr("id", props.id.as_str())?
        .attr("name", props.name.as_str())?;
    if props.error.is_some() {
        input = input.class("flora-ui-checkbox--invalid")?;
        input = input.attr("aria-invalid", "true")?;
    }
    if let Some(described_by) = described_by {
        input = input.attr("aria-describedby", described_by)?;
    }
    if props.checked {
        input = input.attr("checked", "")?;
    }
    if let Some(value) = &props.value {
        input = input.attr("value", value.as_str())?;
    }
    if props.required {
        input = input.attr("required", "")?;
    }
    if props.disabled {
        input = input.attr("disabled", "")?;
    }

    let row = Element::new(Tag::Div)
        .class("flora-ui-checkbox-row")?
        .child(input)
        .child(field_label(&props.id, &props.label)?);

    let mut parts = vec![row];
    parts.extend(hint_element(&props.id, &props.hint)?);
    parts.extend(error_element(&props.id, &props.error)?);
    field_wrapper(props.node_id, parts)
}

/// Builds a form.
///
/// # Errors
///
/// Returns [`ComponentError::Render`] when the action or a class is rejected by
/// the element contract.
pub fn form(props: &FormProps) -> Result<Element, ComponentError> {
    let mut element = Element::new(Tag::Form)
        .class("flora-ui-form")?
        .attr("action", props.action.as_str())?
        .attr("method", props.method.as_str())?;
    if let Some(label) = &props.aria_label {
        element = element.attr("aria-label", label.as_str())?;
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    for child in &props.children {
        element = element.child(child.clone());
    }
    Ok(element)
}

/// Builds a hidden input (CSRF/form token).
///
/// # Errors
///
/// Returns [`ComponentError::InvalidFieldIdentifier`] for a malformed name.
pub fn hidden_input(props: &HiddenInputProps) -> Result<Element, ComponentError> {
    if !valid_field_identifier(&props.name) {
        return Err(ComponentError::InvalidFieldIdentifier(props.name.clone()));
    }
    Ok(Element::new(Tag::Input)
        .attr("type", "hidden")?
        .attr("name", props.name.as_str())?
        .attr("value", props.value.as_str())?)
}

/// Dialog props: accessible label, optional title, body and modal flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogProps {
    /// Accessible name of the dialog; must not be blank.
    pub label: String,
    /// Optional headline before the body; a present title must not be blank.
    pub title: Option<String>,
    /// Body text; must not be blank.
    pub body: String,
    /// Emit `aria-modal="true"`. A `true` value is the caller's promise that
    /// the behaviour layer traps focus; this spec only emits the attribute.
    pub modal: bool,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl DialogProps {
    /// Modal dialog without a title.
    #[must_use]
    pub fn new(label: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            title: None,
            body: body.into(),
            modal: true,
            node_id: None,
        }
    }
}

/// Builds a `role="dialog"` surface with an optional title above the body.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidDialog`] for a blank label, blank body, or a
/// title that is blank after trimming. Returns [`ComponentError::Render`] when a
/// class or attribute is rejected by the element contract.
pub fn dialog(props: &DialogProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidDialog(
            "label is required".to_string(),
        ));
    }
    let body = props.body.trim();
    if body.is_empty() {
        return Err(ComponentError::InvalidDialog(
            "body is required".to_string(),
        ));
    }
    let title = props.title.as_deref().map(str::trim);
    if title.is_some_and(str::is_empty) {
        return Err(ComponentError::InvalidDialog(
            "title must not be blank".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Div)
        .class("flora-ui-dialog")?
        .attr("role", "dialog")?
        .attr("aria-label", label)?;
    if props.modal {
        element = element.attr("aria-modal", "true")?;
    }
    if let Some(title) = title {
        element = element.child(
            Element::new(Tag::Paragraph)
                .class("flora-ui-dialog__title")?
                .text(title),
        );
    }
    element = element.child(
        Element::new(Tag::Paragraph)
            .class("flora-ui-dialog__body")?
            .text(body),
    );
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// One menu item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// Visible label; must not be blank.
    pub label: String,
    /// Render the destructive (`--flora-signal`) variant.
    pub danger: bool,
}

impl MenuItem {
    /// Regular menu item.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            danger: false,
        }
    }

    /// Marks the item as destructive.
    #[must_use]
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

/// Menu props: an accessible label and at least one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuProps {
    /// Accessible name of the `role="menu"` container.
    pub label: String,
    /// Items rendered in order.
    pub items: Vec<MenuItem>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl MenuProps {
    /// Menu with the given accessible name and items.
    #[must_use]
    pub fn new(label: impl Into<String>, items: Vec<MenuItem>) -> Self {
        Self {
            label: label.into(),
            items,
            node_id: None,
        }
    }
}

/// Builds a `role="menu"` list of `role="menuitem"` buttons.
///
/// Menu keyboard handling and roving focus belong to the behaviour layer, so
/// this spec deliberately emits no `tabindex`.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidMenu`] for a blank label, no items, or a
/// blank item label. Returns [`ComponentError::Render`] when a class or
/// attribute is rejected by the element contract.
pub fn menu(props: &MenuProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidMenu("label is required".to_string()));
    }
    if props.items.is_empty() {
        return Err(ComponentError::InvalidMenu(
            "at least one item is required".to_string(),
        ));
    }
    let mut element = Element::new(Tag::Div)
        .class("flora-ui-menu")?
        .attr("role", "menu")?
        .attr("aria-label", label)?;
    for item in &props.items {
        let item_label = item.label.trim();
        if item_label.is_empty() {
            return Err(ComponentError::InvalidMenu(
                "menu item label is required".to_string(),
            ));
        }
        let mut button = Element::new(Tag::Button)
            .class("flora-ui-menu__item")?
            .attr("type", "button")?
            .attr("role", "menuitem")?;
        if item.danger {
            button = button.class("flora-ui-menu__item--danger")?;
        }
        element = element.child(button.text(item_label));
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// One radio option: input id, submitted value and visible label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioOption {
    /// Input and label id; must be a safe HTML identifier.
    pub id: String,
    /// Submitted value; must not be blank.
    pub value: String,
    /// Visible label; must not be blank.
    pub label: String,
    /// Mark this option as selected; at most one option may be checked.
    pub checked: bool,
}

impl RadioOption {
    /// Unchecked option with the given id, value and label.
    #[must_use]
    pub fn new(id: impl Into<String>, value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            label: label.into(),
            checked: false,
        }
    }
}

/// Radio group props: an accessible label, a shared input name and options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioGroupProps {
    /// Accessible name of the `role="radiogroup"` container.
    pub label: String,
    /// Shared `name` of every radio input; must be a safe HTML identifier.
    pub name: String,
    /// Options rendered in order.
    pub options: Vec<RadioOption>,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl RadioGroupProps {
    /// Radio group with the given label, shared name and options.
    #[must_use]
    pub fn new(
        label: impl Into<String>,
        name: impl Into<String>,
        options: Vec<RadioOption>,
    ) -> Self {
        Self {
            label: label.into(),
            name: name.into(),
            options,
            node_id: None,
        }
    }
}

/// Builds a `role="radiogroup"` container with one native radio row per option.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidRadioGroup`] for a blank label, an unsafe
/// `name`, no options, an unsafe or duplicate option id, a blank value, a blank
/// option label, or more than one checked option. Returns
/// [`ComponentError::Render`] when a class or attribute is rejected by the
/// element contract.
pub fn radio_group(props: &RadioGroupProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidRadioGroup(
            "label is required".to_string(),
        ));
    }
    if !valid_field_identifier(&props.name) {
        return Err(ComponentError::InvalidRadioGroup(
            "name must be a safe HTML identifier".to_string(),
        ));
    }
    if props.options.is_empty() {
        return Err(ComponentError::InvalidRadioGroup(
            "at least one option is required".to_string(),
        ));
    }
    let mut seen_ids: Vec<&str> = Vec::with_capacity(props.options.len());
    let mut checked_count = 0_usize;
    let mut element = Element::new(Tag::Div)
        .class("flora-ui-radio-group")?
        .attr("role", "radiogroup")?
        .attr("aria-label", label)?;
    for option in &props.options {
        let id = option.id.trim();
        if !valid_field_identifier(id) {
            return Err(ComponentError::InvalidRadioGroup(
                "option id must be a safe HTML identifier".to_string(),
            ));
        }
        if seen_ids.contains(&id) {
            return Err(ComponentError::InvalidRadioGroup(
                "option ids must be unique".to_string(),
            ));
        }
        seen_ids.push(id);
        let value = option.value.trim();
        if value.is_empty() {
            return Err(ComponentError::InvalidRadioGroup(
                "option value is required".to_string(),
            ));
        }
        let option_label = option.label.trim();
        if option_label.is_empty() {
            return Err(ComponentError::InvalidRadioGroup(
                "option label is required".to_string(),
            ));
        }
        if option.checked {
            checked_count += 1;
        }
        let mut input = Element::new(Tag::Input)
            .class("flora-ui-radio")?
            .attr("type", "radio")?
            .attr("id", id)?
            .attr("name", props.name.as_str())?
            .attr("value", value)?;
        if option.checked {
            input = input.attr("checked", "")?;
        }
        let row = Element::new(Tag::Div)
            .class("flora-ui-radio-row")?
            .child(input)
            .child(
                Element::new(Tag::Label)
                    .class("flora-ui-radio__label")?
                    .attr("for", id)?
                    .text(option_label),
            );
        element = element.child(row);
    }
    if checked_count > 1 {
        return Err(ComponentError::InvalidRadioGroup(
            "at most one option may be checked".to_string(),
        ));
    }
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Switch props: one checkbox input rendered as `role="switch"`, its label and
/// the decorative track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchProps {
    /// Visible label (escaped by the renderer); must not be blank.
    pub label: String,
    /// Form field name submitted by the browser; must be a safe HTML identifier.
    pub name: String,
    /// Checked state (`checked` attribute).
    pub checked: bool,
    /// Optional hydration root id on the label wrapper.
    pub node_id: Option<NodeId>,
}

impl SwitchProps {
    /// Unchecked switch with the given label and name.
    #[must_use]
    pub fn new(label: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            name: name.into(),
            checked: false,
            node_id: None,
        }
    }
}

/// Builds a toggle switch: a `<label>` wrapping a native checkbox with
/// `role="switch"`, an `aria-hidden` track and the visible label text.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidSwitch`] for a blank label or a `name` that
/// is not a safe HTML identifier, or [`ComponentError::Render`] when a class or
/// attribute is rejected by the element contract.
pub fn switch(props: &SwitchProps) -> Result<Element, ComponentError> {
    let label = props.label.trim();
    if label.is_empty() {
        return Err(ComponentError::InvalidSwitch(
            "label is required".to_string(),
        ));
    }
    if !valid_field_identifier(&props.name) {
        return Err(ComponentError::InvalidSwitch(
            "name must be a safe HTML identifier".to_string(),
        ));
    }
    let mut input = Element::new(Tag::Input)
        .class("flora-ui-switch__input")?
        .attr("type", "checkbox")?
        .attr("role", "switch")?
        .attr("name", props.name.as_str())?;
    if props.checked {
        input = input.attr("checked", "")?;
    }
    let track = Element::new(Tag::Span)
        .class("flora-ui-switch__track")?
        .attr("aria-hidden", "true")?;
    let mut element = Element::new(Tag::Label)
        .class("flora-ui-switch")?
        .child(input)
        .child(track)
        .child(
            Element::new(Tag::Span)
                .class("flora-ui-switch__label")?
                .text(label),
        );
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

/// Toast tones mapped to border tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastTone {
    /// Neutral information (`role="status"`).
    Info,
    /// Successful outcome (`role="status"`).
    Success,
    /// Non-blocking warning (`role="alert"`).
    Warning,
    /// Blocking error (`role="alert"`).
    Error,
}

impl ToastTone {
    pub(crate) const fn modifier(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// Toast props: one message with an optional title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastProps {
    /// Tone; selects the border token and the live role.
    pub tone: ToastTone,
    /// Optional headline rendered before the message; blank is rejected.
    pub title: Option<String>,
    /// Message text; must not be blank.
    pub message: String,
    /// Optional hydration root id.
    pub node_id: Option<NodeId>,
}

impl ToastProps {
    /// Toast without a title.
    #[must_use]
    pub fn new(tone: ToastTone, message: impl Into<String>) -> Self {
        Self {
            tone,
            title: None,
            message: message.into(),
            node_id: None,
        }
    }

    /// Toast with a title above the message.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

/// Builds a toast with a tone-dependent live role. Dismissal, timers and focus
/// management belong to the behaviour layer, so this spec emits markup only.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidToast`] for a blank message or a title that
/// is blank after trimming. Returns [`ComponentError::Render`] when a class or
/// attribute is rejected by the element contract.
pub fn toast(props: &ToastProps) -> Result<Element, ComponentError> {
    let message = props.message.trim();
    if message.is_empty() {
        return Err(ComponentError::InvalidToast(
            "message is required".to_string(),
        ));
    }
    let title = props.title.as_deref().map(str::trim);
    if title.is_some_and(str::is_empty) {
        return Err(ComponentError::InvalidToast(
            "title must not be blank".to_string(),
        ));
    }
    let role = match props.tone {
        ToastTone::Warning | ToastTone::Error => "alert",
        ToastTone::Info | ToastTone::Success => "status",
    };
    let mut element = Element::new(Tag::Div)
        .class("flora-ui-toast")?
        .class(format!("flora-ui-toast--{}", props.tone.modifier()))?
        .attr("role", role)?;
    if let Some(title) = title {
        element = element.child(
            Element::new(Tag::Paragraph)
                .class("flora-ui-toast__title")?
                .text(title),
        );
    }
    element = element.child(
        Element::new(Tag::Paragraph)
            .class("flora-ui-toast__message")?
            .text(message),
    );
    if let Some(node_id) = props.node_id {
        element = element.hydration_root(node_id);
    }
    Ok(element)
}

#[cfg(test)]
mod tests {
    use super::*;
    use render_contracts::RenderNode;
    use view_id::NodeId;

    #[test]
    fn button_carries_variant_state_and_label() {
        let mut props = ButtonProps::new("Сохранить");
        props.variant = ButtonVariant::Danger;
        props.disabled = true;
        props.node_id = Some(NodeId::from_domain_key("button", "save", 0));
        let element = button(&props).expect("button");
        assert_eq!(element.tag(), Tag::Button);
        assert_eq!(
            element.classes(),
            ["flora-ui-button", "flora-ui-button--danger"]
        );
        assert_eq!(
            element.attrs(),
            [
                ("type".to_string(), "button".to_string()),
                ("disabled".to_string(), String::new()),
                ("aria-disabled".to_string(), "true".to_string()),
            ]
        );
        assert!(element.node_id().is_some());
        assert_eq!(
            element.children(),
            [RenderNode::Text("Сохранить".to_string())]
        );
    }

    #[test]
    fn text_maps_tone_and_heading_to_tokens() {
        let mut props = TextProps::new("Ошибка");
        props.tone = TextTone::Signal;
        props.heading = Some(Heading::H2);
        let element = text(&props).expect("text");
        assert_eq!(element.tag(), Tag::Heading2);
        assert_eq!(
            element.classes(),
            ["flora-ui-text", "flora-ui-text--signal"]
        );
        assert_eq!(tone_token(TextTone::Signal), COLOR_SIGNAL);
        assert_eq!(tone_token(TextTone::Primary), COLOR_WHITE_TEMPLATE);
        assert_eq!(tone_token(TextTone::Secondary), COLOR_TEXT_SECONDARY);
    }

    #[test]
    fn stack_and_card_compose_children() {
        let child = text(&TextProps::new("Папки")).expect("text");
        let stack_element = stack(&StackProps {
            direction: StackDirection::Horizontal,
            gap: StackGap::Grid,
            children: vec![child.clone().into()],
        })
        .expect("stack");
        assert_eq!(
            stack_element.classes(),
            [
                "flora-ui-stack",
                "flora-ui-stack--horizontal",
                "flora-ui-stack--gap-grid",
            ]
        );
        assert_eq!(stack_element.children(), [RenderNode::Element(child)]);

        let card_element = card(&CardProps {
            node_id: Some(NodeId::from_domain_key("card", "folders", 0)),
            children: vec![RenderNode::Element(stack_element)],
        })
        .expect("card");
        assert_eq!(card_element.classes(), ["flora-ui-card"]);
        assert!(card_element.node_id().is_some());
    }

    #[test]
    fn every_component_class_is_namespaced() {
        let props = ButtonProps::new("x");
        let element = button(&props).expect("button");
        for class in element.classes() {
            assert!(class.starts_with("flora-ui-"), "{class}");
        }
        for tone in [TextTone::Primary, TextTone::Secondary, TextTone::Signal] {
            let mut props = TextProps::new("x");
            props.tone = tone;
            let element = text(&props).expect("text");
            for class in element.classes() {
                assert!(class.starts_with("flora-ui-"), "{class}");
            }
        }
    }

    #[test]
    fn link_sets_variant_current_and_hydration_id() {
        let mut props = LinkProps::new("/rules", "Rules");
        props.variant = LinkVariant::Nav;
        props.current = true;
        props.node_id = Some(NodeId::from_domain_key("nav", "rules", 0));
        let element = link(&props).expect("link");
        assert_eq!(element.tag(), Tag::Anchor);
        assert_eq!(element.classes(), ["flora-ui-link", "flora-ui-link--nav"]);
        assert!(
            element
                .attrs()
                .contains(&("aria-current".to_string(), "page".to_string()))
        );
        assert!(
            element
                .attrs()
                .contains(&("href".to_string(), "/rules".to_string()))
        );
        assert!(element.node_id().is_some());
    }

    #[test]
    fn list_preserves_order_label_and_plain_marker() {
        let item = list_item(vec![RenderNode::Text("one".to_string())]).expect("item");
        let mut props = ListProps {
            kind: ListKind::Ordered,
            aria_label: Some("Rules".to_string()),
            plain: true,
            children: vec![item.clone().into()],
            ..ListProps::default()
        };
        let element = list(&props).expect("list");
        assert_eq!(element.tag(), Tag::OrderedList);
        assert_eq!(element.classes(), ["flora-ui-list", "flora-ui-list--plain"]);
        assert!(
            element
                .attrs()
                .contains(&("aria-label".to_string(), "Rules".to_string()))
        );
        assert_eq!(element.children(), [RenderNode::Element(item)]);

        props.kind = ListKind::Unordered;
        let unordered = list(&props).expect("unordered");
        assert_eq!(unordered.tag(), Tag::List);
    }

    #[test]
    fn list_emits_aria_live_only_for_a_non_blank_value() {
        let mut props = ListProps {
            aria_live: Some("polite".to_string()),
            ..ListProps::default()
        };
        let element = list(&props).expect("list");
        assert!(
            element
                .attrs()
                .contains(&("aria-live".to_string(), "polite".to_string()))
        );

        props.aria_live = None;
        let element = list(&props).expect("list");
        assert!(!element.attrs().iter().any(|(name, _)| name == "aria-live"));

        props.aria_live = Some("   ".to_string());
        let element = list(&props).expect("list");
        assert!(!element.attrs().iter().any(|(name, _)| name == "aria-live"));

        props.aria_live = Some("  assertive  ".to_string());
        let element = list(&props).expect("list");
        assert!(
            element
                .attrs()
                .contains(&("aria-live".to_string(), "assertive".to_string()))
        );
    }

    #[test]
    fn component_css_uses_only_generated_tokens() {
        let defined: std::collections::BTreeSet<&str> = flora_tokens::TOKENS_CSS
            .lines()
            .filter_map(|line| line.trim().strip_prefix("--"))
            .filter_map(|line| line.split_once(':'))
            .map(|(name, _)| name)
            .collect();
        let mut seen = 0;
        for chunk in COMPONENT_CSS.split("var(--").skip(1) {
            let name = chunk.split(')').next().expect("closing paren");
            seen += 1;
            assert!(defined.contains(name), "undefined token --{name}");
        }
        assert!(seen > 0, "component css must consume tokens");
    }

    #[test]
    fn field_wires_label_input_hint_and_error() {
        let mut props = FieldProps::new("settings-email", "email", "Email");
        props.kind = InputType::Email;
        props.value = Some("a@example.com".to_string());
        props.required = true;
        props.autocomplete = Some("email".to_string());
        props.hint = Some("We never share it.".to_string());
        props.error = Some("Enter a valid email.".to_string());
        props.node_id = Some(NodeId::from_domain_key("field", "email", 0));
        let element = field(&props).expect("field");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-field"]);
        assert!(element.node_id().is_some());

        let children = element.children();
        let RenderNode::Element(label) = &children[0] else {
            panic!("label first")
        };
        assert_eq!(label.tag(), Tag::Label);
        assert_eq!(label.classes(), ["flora-ui-field__label"]);
        assert!(
            label
                .attrs()
                .contains(&("for".to_string(), "settings-email".to_string()))
        );

        let RenderNode::Element(input) = &children[1] else {
            panic!("input second")
        };
        assert_eq!(input.tag(), Tag::Input);
        assert_eq!(
            input.classes(),
            ["flora-ui-input", "flora-ui-input--invalid"]
        );
        for expected in [
            ("id", "settings-email"),
            ("name", "email"),
            ("type", "email"),
            ("value", "a@example.com"),
            ("required", ""),
            ("autocomplete", "email"),
            ("aria-invalid", "true"),
            (
                "aria-describedby",
                "settings-email-hint settings-email-error",
            ),
        ] {
            assert!(
                input
                    .attrs()
                    .contains(&(expected.0.to_string(), expected.1.to_string())),
                "{expected:?}"
            );
        }

        let RenderNode::Element(hint) = &children[2] else {
            panic!("hint third")
        };
        assert_eq!(hint.tag(), Tag::Paragraph);
        assert!(
            hint.attrs()
                .contains(&("id".to_string(), "settings-email-hint".to_string()))
        );

        let RenderNode::Element(error) = &children[3] else {
            panic!("error fourth")
        };
        assert_eq!(error.classes(), ["flora-ui-field__error"]);
        assert!(
            error
                .attrs()
                .contains(&("role".to_string(), "alert".to_string()))
        );
    }

    #[test]
    fn field_without_optional_parts_stays_minimal() {
        let element = field(&FieldProps::new("search", "q", "Search")).expect("field");
        let children = element.children();
        assert_eq!(children.len(), 2, "label + input only");
        let RenderNode::Element(input) = &children[1] else {
            panic!("input")
        };
        assert_eq!(input.classes(), ["flora-ui-input"]);
        assert!(
            !input
                .attrs()
                .iter()
                .any(|(name, _)| name == "aria-describedby" || name == "aria-invalid")
        );
    }

    #[test]
    fn field_rejects_unsafe_identifiers() {
        for (id, name) in [
            ("bad id", "q"),
            ("q\"", "q"),
            ("ok", "a<b"),
            ("", "q"),
            ("1st", "q"),
        ] {
            let props = FieldProps::new(id, name, "Label");
            assert!(
                matches!(
                    field(&props),
                    Err(ComponentError::InvalidFieldIdentifier(_))
                ),
                "{id:?}/{name:?}"
            );
        }
        assert!(valid_field_identifier("settings-email"));
        assert!(valid_field_identifier("display_name"));
    }

    #[test]
    fn form_and_hidden_input_expose_the_submission_contract() {
        let hidden = hidden_input(&HiddenInputProps {
            name: "csrf_token".to_string(),
            value: "token-value".to_string(),
        })
        .expect("hidden");
        assert_eq!(hidden.tag(), Tag::Input);
        assert!(hidden.classes().is_empty());
        assert_eq!(
            hidden.attrs(),
            [
                ("type".to_string(), "hidden".to_string()),
                ("name".to_string(), "csrf_token".to_string()),
                ("value".to_string(), "token-value".to_string()),
            ]
        );

        let field_element = field(&FieldProps::new("email", "email", "Email")).expect("field");
        let mut props = FormProps::new("/settings");
        props.method = FormMethod::Post;
        props.aria_label = Some("Settings".to_string());
        props.children.push(RenderNode::Element(hidden));
        props.children.push(RenderNode::Element(field_element));
        let element = form(&props).expect("form");
        assert_eq!(element.tag(), Tag::Form);
        assert_eq!(element.classes(), ["flora-ui-form"]);
        assert!(
            element
                .attrs()
                .contains(&("action".to_string(), "/settings".to_string()))
        );
        assert!(
            element
                .attrs()
                .contains(&("method".to_string(), "post".to_string()))
        );
        assert!(
            element
                .attrs()
                .contains(&("aria-label".to_string(), "Settings".to_string()))
        );
        assert_eq!(element.children().len(), 2);
    }

    #[test]
    fn submit_button_sets_the_native_type() {
        let mut props = ButtonProps::new("Save");
        props.button_type = ButtonType::Submit;
        let element = button(&props).expect("button");
        assert!(
            element
                .attrs()
                .contains(&("type".to_string(), "submit".to_string()))
        );
    }

    #[test]
    fn textarea_wires_rows_text_hint_and_error() {
        let mut props = TextareaProps::new("settings-bio", "bio", "Bio");
        props.value = Some("Hello".to_string());
        props.placeholder = Some("Tell us about yourself".to_string());
        props.rows = 6;
        props.max_length = Some(280);
        props.required = true;
        props.autocomplete = Some("off".to_string());
        props.hint = Some("Up to 280 characters.".to_string());
        props.error = Some("Bio is too long.".to_string());
        props.node_id = Some(NodeId::from_domain_key("field", "bio", 0));
        let element = textarea(&props).expect("textarea");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-field"]);
        assert!(element.node_id().is_some());

        let children = element.children();
        assert_eq!(children.len(), 4, "label + textarea + hint + error");
        let RenderNode::Element(label) = &children[0] else {
            panic!("label first")
        };
        assert!(
            label
                .attrs()
                .contains(&("for".to_string(), "settings-bio".to_string()))
        );

        let RenderNode::Element(control) = &children[1] else {
            panic!("textarea second")
        };
        assert_eq!(control.tag(), Tag::Textarea);
        assert_eq!(
            control.classes(),
            [
                "flora-ui-input",
                "flora-ui-textarea",
                "flora-ui-input--invalid"
            ]
        );
        for expected in [
            ("id", "settings-bio"),
            ("name", "bio"),
            ("rows", "6"),
            ("required", ""),
            ("autocomplete", "off"),
            ("placeholder", "Tell us about yourself"),
            ("maxlength", "280"),
            ("aria-invalid", "true"),
            ("aria-describedby", "settings-bio-hint settings-bio-error"),
        ] {
            assert!(
                control
                    .attrs()
                    .contains(&(expected.0.to_string(), expected.1.to_string())),
                "{expected:?}"
            );
        }
        assert_eq!(control.children(), [RenderNode::Text("Hello".to_string())]);
    }

    #[test]
    fn textarea_without_value_stays_empty() {
        let element = textarea(&TextareaProps::new("bio", "bio", "Bio")).expect("textarea");
        let RenderNode::Element(control) = &element.children()[1] else {
            panic!("textarea")
        };
        assert_eq!(control.classes(), ["flora-ui-input", "flora-ui-textarea"]);
        assert!(control.children().is_empty());
        assert_eq!(
            control
                .attrs()
                .iter()
                .find(|(name, _)| name == "rows")
                .map(|(_, value)| value.as_str()),
            Some("4")
        );
    }

    #[test]
    fn select_renders_native_options() {
        let mut props = SelectProps::new("settings-locale", "locale", "Locale");
        props.required = true;
        let mut ru = SelectOption::new("ru", "Russian");
        ru.selected = true;
        let mut en = SelectOption::new("en", "English");
        en.disabled = true;
        props.options = vec![ru, en];
        let element = select(&props).expect("select");
        assert_eq!(element.tag(), Tag::Div);

        let children = element.children();
        let RenderNode::Element(control) = &children[1] else {
            panic!("select second")
        };
        assert_eq!(control.tag(), Tag::Select);
        assert_eq!(control.classes(), ["flora-ui-input", "flora-ui-select"]);
        assert!(
            control
                .attrs()
                .contains(&("required".to_string(), String::new()))
        );
        let options = control.children();
        assert_eq!(options.len(), 2);
        let RenderNode::Element(first) = &options[0] else {
            panic!("first option")
        };
        assert_eq!(first.tag(), Tag::Option);
        assert!(
            first
                .attrs()
                .contains(&("value".to_string(), "ru".to_string()))
        );
        assert!(
            first
                .attrs()
                .contains(&("selected".to_string(), String::new()))
        );
        assert_eq!(first.children(), [RenderNode::Text("Russian".to_string())]);
        let RenderNode::Element(second) = &options[1] else {
            panic!("second option")
        };
        assert!(
            !second.attrs().iter().any(|(name, _)| name == "selected"),
            "only the selected option carries the attribute"
        );
        assert!(
            second
                .attrs()
                .contains(&("disabled".to_string(), String::new()))
        );
    }

    #[test]
    fn checkbox_renders_row_state_and_aria() {
        let mut props = CheckboxProps::new("settings-news", "news", "Newsletter");
        props.value = Some("yes".to_string());
        props.checked = true;
        props.required = true;
        props.hint = Some("Weekly digest.".to_string());
        props.error = Some("Consent is required.".to_string());
        let element = checkbox(&props).expect("checkbox");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-field"]);

        let children = element.children();
        assert_eq!(children.len(), 3, "row + hint + error");
        let RenderNode::Element(row) = &children[0] else {
            panic!("row first")
        };
        assert_eq!(row.classes(), ["flora-ui-checkbox-row"]);

        let row_children = row.children();
        assert_eq!(row_children.len(), 2);
        let RenderNode::Element(input) = &row_children[0] else {
            panic!("input first")
        };
        assert_eq!(input.tag(), Tag::Input);
        assert_eq!(
            input.classes(),
            ["flora-ui-checkbox", "flora-ui-checkbox--invalid"]
        );
        for expected in [
            ("type", "checkbox"),
            ("id", "settings-news"),
            ("name", "news"),
            ("checked", ""),
            ("value", "yes"),
            ("required", ""),
            ("aria-invalid", "true"),
            ("aria-describedby", "settings-news-hint settings-news-error"),
        ] {
            assert!(
                input
                    .attrs()
                    .contains(&(expected.0.to_string(), expected.1.to_string())),
                "{expected:?}"
            );
        }

        let RenderNode::Element(label) = &row_children[1] else {
            panic!("label second")
        };
        assert_eq!(label.tag(), Tag::Label);
        assert!(
            label
                .attrs()
                .contains(&("for".to_string(), "settings-news".to_string()))
        );
    }

    #[test]
    fn badge_renders_label_tone_and_dot_state() {
        let mut props = BadgeProps::new("3");
        props.tone = BadgeTone::Accent;
        let element = badge(&props).expect("badge");
        assert_eq!(element.tag(), Tag::Span);
        assert_eq!(
            element.classes(),
            ["flora-ui-badge", "flora-ui-badge--accent"]
        );
        assert!(element.attrs().is_empty());
        assert_eq!(element.children(), [RenderNode::Text("3".to_string())]);

        let neutral = badge(&BadgeProps::new("new")).expect("neutral badge");
        assert_eq!(
            neutral.classes(),
            ["flora-ui-badge", "flora-ui-badge--neutral"]
        );

        let mut dot = BadgeProps::new("");
        dot.dot = true;
        dot.tone = BadgeTone::Signal;
        dot.aria_label = Some("Online".to_string());
        dot.node_id = Some(NodeId::from_domain_key("badge", "online", 0));
        let element = badge(&dot).expect("dot badge");
        assert_eq!(
            element.classes(),
            [
                "flora-ui-badge",
                "flora-ui-badge--signal",
                "flora-ui-badge--dot",
            ]
        );
        assert!(
            element
                .attrs()
                .contains(&("aria-label".to_string(), "Online".to_string()))
        );
        assert!(element.node_id().is_some());
        assert!(element.children().is_empty(), "dot badge renders no text");
    }

    #[test]
    fn badge_rejects_inconsistent_configuration() {
        let mut dot_with_text = BadgeProps::new("7");
        dot_with_text.dot = true;
        dot_with_text.aria_label = Some("Online".to_string());
        assert!(matches!(
            badge(&dot_with_text),
            Err(ComponentError::InvalidBadge(_))
        ));

        let mut dot_without_label = BadgeProps::new("");
        dot_without_label.dot = true;
        assert!(matches!(
            badge(&dot_without_label),
            Err(ComponentError::InvalidBadge(_))
        ));

        let mut blank_dot_label = BadgeProps::new("");
        blank_dot_label.dot = true;
        blank_dot_label.aria_label = Some("   ".to_string());
        assert!(matches!(
            badge(&blank_dot_label),
            Err(ComponentError::InvalidBadge(_))
        ));

        assert!(matches!(
            badge(&BadgeProps::new("   ")),
            Err(ComponentError::InvalidBadge(_))
        ));
    }

    #[test]
    fn avatar_renders_image_or_initials_with_accessible_name() {
        let mut props = AvatarProps::new(" Ada Lovelace ");
        props.image_url = Some(" https://cdn.example/ada.png ".to_string());
        props.size = AvatarSize::Large;
        props.node_id = Some(NodeId::from_domain_key("avatar", "ada", 0));
        let element = avatar(&props).expect("avatar image");
        assert_eq!(element.tag(), Tag::Span);
        assert_eq!(
            element.classes(),
            ["flora-ui-avatar", "flora-ui-avatar--large"]
        );
        assert!(
            element
                .attrs()
                .contains(&("role".to_string(), "img".to_string()))
        );
        assert!(
            element
                .attrs()
                .contains(&("aria-label".to_string(), "Ada Lovelace".to_string()))
        );
        assert!(element.node_id().is_some());

        let [RenderNode::Element(image)] = element.children() else {
            panic!("avatar renders one child")
        };
        assert_eq!(image.tag(), Tag::Image);
        assert_eq!(image.classes(), ["flora-ui-avatar__image"]);
        assert!(
            image
                .attrs()
                .contains(&("src".to_string(), "https://cdn.example/ada.png".to_string()))
        );
        assert!(image.attrs().contains(&("alt".to_string(), String::new())));

        let mut fallback = AvatarProps::new("Ada");
        fallback.initials = Some(" AL ".to_string());
        fallback.size = AvatarSize::Small;
        let element = avatar(&fallback).expect("avatar initials");
        assert_eq!(
            element.classes(),
            ["flora-ui-avatar", "flora-ui-avatar--small"]
        );
        let [RenderNode::Element(initials)] = element.children() else {
            panic!("avatar renders one child")
        };
        assert_eq!(initials.tag(), Tag::Span);
        assert_eq!(initials.classes(), ["flora-ui-avatar__initials"]);
        assert!(
            initials
                .attrs()
                .contains(&("aria-hidden".to_string(), "true".to_string()))
        );
        assert_eq!(initials.children(), [RenderNode::Text("AL".to_string())]);
    }

    #[test]
    fn avatar_requires_display_name_and_fallback() {
        assert!(matches!(
            avatar(&AvatarProps::new("   ")),
            Err(ComponentError::InvalidAvatar(_))
        ));

        assert!(matches!(
            avatar(&AvatarProps::new("Ada")),
            Err(ComponentError::InvalidAvatar(_))
        ));

        let mut blank_initials = AvatarProps::new("Ada");
        blank_initials.initials = Some("   ".to_string());
        assert!(matches!(
            avatar(&blank_initials),
            Err(ComponentError::InvalidAvatar(_))
        ));

        let mut blank_image = AvatarProps::new("Ada");
        blank_image.image_url = Some("   ".to_string());
        blank_image.initials = Some("AL".to_string());
        let element = avatar(&blank_image).expect("blank image falls back to initials");
        let [RenderNode::Element(initials)] = element.children() else {
            panic!("initials fallback")
        };
        assert_eq!(initials.classes(), ["flora-ui-avatar__initials"]);
    }

    #[test]
    fn skeleton_renders_shape_extra_class_and_hidden_state() {
        let mut props = SkeletonProps::new(SkeletonShape::Circle);
        props.class = "flora-ui-skeleton-test".to_string();
        props.node_id = Some(NodeId::from_domain_key("skeleton", "avatar", 0));
        let element = skeleton(&props).expect("skeleton");
        assert_eq!(element.tag(), Tag::Span);
        assert_eq!(
            element.classes(),
            [
                "flora-ui-skeleton",
                "flora-ui-skeleton--circle",
                "flora-ui-skeleton-test",
            ]
        );
        assert!(
            element
                .attrs()
                .contains(&("aria-hidden".to_string(), "true".to_string()))
        );
        assert!(element.node_id().is_some());
        assert!(element.children().is_empty());

        let line = skeleton(&SkeletonProps::new(SkeletonShape::Line)).expect("line");
        assert_eq!(
            line.classes(),
            ["flora-ui-skeleton", "flora-ui-skeleton--line"]
        );
        let block = skeleton(&SkeletonProps::new(SkeletonShape::Block)).expect("block");
        assert_eq!(
            block.classes(),
            ["flora-ui-skeleton", "flora-ui-skeleton--block"]
        );
    }

    #[test]
    fn skeleton_rejects_malformed_extra_class() {
        let mut props = SkeletonProps::new(SkeletonShape::Block);
        props.class = "two classes".to_string();
        assert!(matches!(
            skeleton(&props),
            Err(ComponentError::Render(RenderError::InvalidClass(_)))
        ));
    }

    #[test]
    fn form_controls_reject_unsafe_identifiers() {
        for (id, name) in [("bad id", "q"), ("ok", "a<b"), ("", "q"), ("1st", "q")] {
            assert!(
                matches!(
                    textarea(&TextareaProps::new(id, name, "Label")),
                    Err(ComponentError::InvalidFieldIdentifier(_))
                ),
                "textarea {id:?}/{name:?}"
            );
            assert!(
                matches!(
                    select(&SelectProps::new(id, name, "Label")),
                    Err(ComponentError::InvalidFieldIdentifier(_))
                ),
                "select {id:?}/{name:?}"
            );
            assert!(
                matches!(
                    checkbox(&CheckboxProps::new(id, name, "Label")),
                    Err(ComponentError::InvalidFieldIdentifier(_))
                ),
                "checkbox {id:?}/{name:?}"
            );
        }
    }

    #[test]
    fn divider_renders_orientation_and_separator_role() {
        let mut props = DividerProps::new(DividerOrientation::Horizontal);
        props.node_id = Some(NodeId::from_domain_key("divider", "folders", 0));
        let element = divider(&props).expect("divider");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(
            element.classes(),
            ["flora-ui-divider", "flora-ui-divider--horizontal"]
        );
        assert_eq!(
            element.attrs(),
            [
                ("role".to_string(), "separator".to_string()),
                ("aria-orientation".to_string(), "horizontal".to_string()),
            ]
        );
        assert!(element.children().is_empty(), "divider renders no text");
        assert!(element.node_id().is_some());

        let vertical = divider(&DividerProps::new(DividerOrientation::Vertical)).expect("vertical");
        assert_eq!(
            vertical.classes(),
            ["flora-ui-divider", "flora-ui-divider--vertical"]
        );
        assert!(
            vertical
                .attrs()
                .contains(&("aria-orientation".to_string(), "vertical".to_string()))
        );
        assert!(vertical.node_id().is_none());
    }

    #[test]
    fn spinner_requires_label_and_renders_status_ring() {
        assert!(matches!(
            spinner(&SpinnerProps::new("   ")),
            Err(ComponentError::InvalidSpinner(_))
        ));

        let mut props = SpinnerProps::new(" Loading ");
        props.size = SpinnerSize::Large;
        props.node_id = Some(NodeId::from_domain_key("spinner", "messages", 0));
        let element = spinner(&props).expect("spinner");
        assert_eq!(element.tag(), Tag::Span);
        assert_eq!(
            element.classes(),
            ["flora-ui-spinner", "flora-ui-spinner--lg"]
        );
        assert_eq!(
            element.attrs(),
            [
                ("role".to_string(), "status".to_string()),
                ("aria-label".to_string(), "Loading".to_string()),
            ]
        );
        assert!(element.node_id().is_some());

        let [RenderNode::Element(ring)] = element.children() else {
            panic!("spinner renders one ring")
        };
        assert_eq!(ring.classes(), ["flora-ui-spinner__ring"]);
        assert!(
            ring.attrs()
                .contains(&("aria-hidden".to_string(), "true".to_string()))
        );
        assert!(ring.children().is_empty());

        assert_eq!(SpinnerSize::Small.modifier(), "sm");
        assert_eq!(SpinnerSize::Medium.modifier(), "md");
    }

    #[test]
    fn empty_state_requires_title_and_optional_description() {
        assert!(matches!(
            empty_state(&EmptyStateProps::new("  ")),
            Err(ComponentError::InvalidEmptyState(_))
        ));

        let minimal = empty_state(&EmptyStateProps::new(" Nothing here ")).expect("empty state");
        assert_eq!(minimal.tag(), Tag::Section);
        assert_eq!(minimal.classes(), ["flora-ui-empty-state"]);
        let [RenderNode::Element(title)] = minimal.children() else {
            panic!("title only")
        };
        assert_eq!(title.tag(), Tag::Heading2);
        assert_eq!(title.classes(), ["flora-ui-empty-state__title"]);
        assert_eq!(
            title.children(),
            [RenderNode::Text("Nothing here".to_string())]
        );
        assert!(minimal.node_id().is_none());

        let mut described = EmptyStateProps::new("Nothing here");
        described.description = Some("  Try another search.  ".to_string());
        let element = empty_state(&described).expect("described state");
        let children = element.children();
        assert_eq!(children.len(), 2, "title + description");
        let RenderNode::Element(description) = &children[1] else {
            panic!("description second")
        };
        assert_eq!(description.tag(), Tag::Paragraph);
        assert_eq!(description.classes(), ["flora-ui-empty-state__description"]);
        assert_eq!(
            description.children(),
            [RenderNode::Text("Try another search.".to_string())]
        );

        let mut blank = EmptyStateProps::new("Nothing here");
        blank.description = Some("   ".to_string());
        let element = empty_state(&blank).expect("blank description");
        assert_eq!(element.children().len(), 1, "blank description is omitted");
    }

    #[test]
    fn chip_requires_label_and_renders_tone() {
        assert!(matches!(
            chip(&ChipProps::new("")),
            Err(ComponentError::InvalidChip(_))
        ));
        assert!(matches!(
            chip(&ChipProps::new("   ")),
            Err(ComponentError::InvalidChip(_))
        ));

        let neutral = chip(&ChipProps::new(" New ")).expect("neutral chip");
        assert_eq!(neutral.tag(), Tag::Span);
        assert_eq!(
            neutral.classes(),
            ["flora-ui-chip", "flora-ui-chip--neutral"]
        );
        assert!(neutral.attrs().is_empty());
        assert_eq!(neutral.children(), [RenderNode::Text("New".to_string())]);

        let mut props = ChipProps::new("Featured");
        props.tone = ChipTone::Accent;
        props.node_id = Some(NodeId::from_domain_key("chip", "featured", 0));
        let accent = chip(&props).expect("accent chip");
        assert_eq!(accent.classes(), ["flora-ui-chip", "flora-ui-chip--accent"]);
        assert_eq!(
            accent.children(),
            [RenderNode::Text("Featured".to_string())]
        );
        assert!(accent.node_id().is_some());
    }

    #[test]
    fn alert_requires_message_and_maps_tone_to_role() {
        for message in ["", "   "] {
            assert!(
                matches!(
                    alert(&AlertProps::new(message)),
                    Err(ComponentError::InvalidAlert(_))
                ),
                "{message:?}"
            );
        }
        for (tone, role) in [
            (AlertTone::Info, "status"),
            (AlertTone::Success, "status"),
            (AlertTone::Warning, "alert"),
            (AlertTone::Error, "alert"),
        ] {
            let mut props = AlertProps::new("Body");
            props.tone = tone;
            let element = alert(&props).expect("alert");
            assert_eq!(element.tag(), Tag::Div);
            assert_eq!(element.classes()[0], "flora-ui-alert");
            assert_eq!(
                element.classes()[1],
                format!("flora-ui-alert--{}", tone.modifier())
            );
            assert!(
                element
                    .attrs()
                    .contains(&("role".to_string(), role.to_string())),
                "{tone:?}"
            );
        }
    }

    #[test]
    fn alert_renders_optional_title_and_hydration_id() {
        let mut props = AlertProps::new("  Session expires soon.  ");
        let element = alert(&props).expect("alert");
        let [RenderNode::Element(message)] = element.children() else {
            panic!("message only")
        };
        assert_eq!(message.tag(), Tag::Paragraph);
        assert_eq!(message.classes(), ["flora-ui-alert__message"]);
        assert_eq!(
            message.children(),
            [RenderNode::Text("Session expires soon.".to_string())]
        );
        assert!(element.node_id().is_none());

        props.title = Some("   ".to_string());
        let element = alert(&props).expect("blank title");
        assert_eq!(element.children().len(), 1, "blank title is omitted");

        props.title = Some("  Heads up  ".to_string());
        props.node_id = Some(NodeId::from_domain_key("alert", "session", 0));
        let element = alert(&props).expect("titled alert");
        assert!(element.node_id().is_some());
        let children = element.children();
        assert_eq!(children.len(), 2, "title + message");
        let RenderNode::Element(title) = &children[0] else {
            panic!("title first")
        };
        assert_eq!(title.tag(), Tag::Paragraph);
        assert_eq!(title.classes(), ["flora-ui-alert__title"]);
        assert_eq!(title.children(), [RenderNode::Text("Heads up".to_string())]);
        let RenderNode::Element(message) = &children[1] else {
            panic!("message second")
        };
        assert_eq!(message.classes(), ["flora-ui-alert__message"]);
    }

    #[test]
    fn pagination_requires_label_links_and_usable_fields() {
        assert!(matches!(
            pagination(&PaginationProps::new("   ")),
            Err(ComponentError::InvalidPagination(_))
        ));

        assert!(matches!(
            pagination(&PaginationProps::new("Pages")),
            Err(ComponentError::InvalidPagination(_))
        ));

        let mut blank_href = PaginationProps::new("Pages");
        blank_href.previous = Some(PaginationLink::new("   ", "Newer"));
        assert!(matches!(
            pagination(&blank_href),
            Err(ComponentError::InvalidPagination(_))
        ));

        let mut blank_link_label = PaginationProps::new("Pages");
        blank_link_label.next = Some(PaginationLink::new("/feed?page=2", "  "));
        assert!(matches!(
            pagination(&blank_link_label),
            Err(ComponentError::InvalidPagination(_))
        ));
    }

    #[test]
    fn pagination_renders_previous_then_next_with_rel() {
        let mut props = PaginationProps::new(" Folder pages ");
        props.previous = Some(PaginationLink::new(" /folders?page=1 ", " Newer "));
        props.next = Some(PaginationLink::new("/folders?page=3", " Older "));
        props.node_id = Some(NodeId::from_domain_key("pagination", "folders", 0));
        let element = pagination(&props).expect("pagination");
        assert_eq!(element.tag(), Tag::Nav);
        assert_eq!(element.classes(), ["flora-ui-pagination"]);
        assert_eq!(
            element.attrs(),
            [("aria-label".to_string(), "Folder pages".to_string())]
        );
        assert!(element.node_id().is_some());

        let children = element.children();
        assert_eq!(children.len(), 2);
        let RenderNode::Element(previous) = &children[0] else {
            panic!("previous first")
        };
        assert_eq!(previous.tag(), Tag::Anchor);
        assert_eq!(previous.classes(), ["flora-ui-pagination__link"]);
        assert_eq!(
            previous.attrs(),
            [
                ("rel".to_string(), "prev".to_string()),
                ("href".to_string(), "/folders?page=1".to_string()),
            ]
        );
        assert_eq!(previous.children(), [RenderNode::Text("Newer".to_string())]);

        let RenderNode::Element(next) = &children[1] else {
            panic!("next second")
        };
        assert!(
            next.attrs()
                .contains(&("rel".to_string(), "next".to_string()))
        );
        assert_eq!(next.children(), [RenderNode::Text("Older".to_string())]);

        let mut only_next = PaginationProps::new("Pages");
        only_next.next = Some(PaginationLink::new("/feed?page=2", "Next"));
        let element = pagination(&only_next).expect("next only");
        let [RenderNode::Element(link)] = element.children() else {
            panic!("one link")
        };
        assert!(
            link.attrs()
                .contains(&("rel".to_string(), "next".to_string()))
        );
    }

    #[test]
    fn pagination_renders_status_class_and_per_link_ids() {
        let previous_id = NodeId::from_domain_key("pagination", "/feed?page=1", 0);
        let next_id = NodeId::from_domain_key("pagination", "/feed?page=3", 0);
        let mut props = PaginationProps::new(" Feed pages ");
        props.previous =
            Some(PaginationLink::new(" /feed?page=1 ", " Newer ").with_node_id(previous_id));
        props.next = Some(PaginationLink::new(" /feed?page=3 ", " Older ").with_node_id(next_id));
        props.status = Some("  Page 2 of 5  ".to_string());
        props.class = "flora-ui-pagination-test".to_string();
        let element = pagination(&props).expect("pagination");
        assert_eq!(
            element.classes(),
            ["flora-ui-pagination", "flora-ui-pagination-test"]
        );

        let children = element.children();
        assert_eq!(children.len(), 3, "previous + status + next");
        let RenderNode::Element(previous) = &children[0] else {
            panic!("previous first")
        };
        assert_eq!(previous.node_id(), Some(previous_id));

        let RenderNode::Element(status) = &children[1] else {
            panic!("status second")
        };
        assert_eq!(status.tag(), Tag::Span);
        assert_eq!(status.classes(), ["flora-ui-pagination__status"]);
        assert_eq!(
            status.children(),
            [RenderNode::Text("Page 2 of 5".to_string())]
        );

        let RenderNode::Element(next) = &children[2] else {
            panic!("next third")
        };
        assert_eq!(next.node_id(), Some(next_id));
    }

    #[test]
    fn pagination_omits_absent_and_blank_status() {
        let mut props = PaginationProps::new("Pages");
        props.previous = Some(PaginationLink::new("/feed?page=1", "Newer"));
        props.next = Some(PaginationLink::new("/feed?page=3", "Older"));
        let element = pagination(&props).expect("pagination");
        assert_eq!(element.children().len(), 2, "links only");
        assert_eq!(element.classes(), ["flora-ui-pagination"]);

        props.status = Some("   ".to_string());
        let element = pagination(&props).expect("blank status");
        assert_eq!(element.children().len(), 2, "blank status is omitted");
    }

    #[test]
    fn pagination_link_without_node_id_stays_unhydrated() {
        let link = PaginationLink::new("/feed?page=1", "Newer");
        assert!(link.node_id.is_none());

        let mut props = PaginationProps::new("Pages");
        props.previous = Some(link);
        let element = pagination(&props).expect("pagination");
        let RenderNode::Element(previous) = &element.children()[0] else {
            panic!("previous")
        };
        assert!(previous.node_id().is_none());
    }

    #[test]
    fn stat_requires_value_and_label_and_renders_parts() {
        assert!(matches!(
            stat(&StatProps::new("   ", "Members")),
            Err(ComponentError::InvalidStat(_))
        ));
        assert!(matches!(
            stat(&StatProps::new("1284", "   ")),
            Err(ComponentError::InvalidStat(_))
        ));

        let mut props = StatProps::new(" 1 284 ", " Members ");
        props.node_id = Some(NodeId::from_domain_key("stat", "members", 0));
        let element = stat(&props).expect("stat");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-stat"]);
        assert!(element.node_id().is_some());

        let children = element.children();
        assert_eq!(children.len(), 2);
        let RenderNode::Element(value) = &children[0] else {
            panic!("value first")
        };
        assert_eq!(value.tag(), Tag::Span);
        assert_eq!(value.classes(), ["flora-ui-stat__value"]);
        assert_eq!(value.children(), [RenderNode::Text("1 284".to_string())]);
        let RenderNode::Element(label) = &children[1] else {
            panic!("label second")
        };
        assert_eq!(label.tag(), Tag::Span);
        assert_eq!(label.classes(), ["flora-ui-stat__label"]);
        assert_eq!(label.children(), [RenderNode::Text("Members".to_string())]);
    }

    #[test]
    fn table_renders_caption_head_scope_and_body_cells() {
        let mut props = TableProps::new(" Members ");
        props.columns = vec![
            TableColumn::new(" Name "),
            TableColumn::new("Role"),
            TableColumn::new("Note"),
        ];
        props.rows = vec![
            TableRow::new(vec!["Ada".to_string(), "Admin".to_string(), String::new()]),
            TableRow::new(vec![
                "Bob".to_string(),
                "Member".to_string(),
                "Invited".to_string(),
            ]),
        ];
        props.node_id = Some(NodeId::from_domain_key("table", "members", 0));
        let element = table(&props).expect("table");
        assert_eq!(element.tag(), Tag::Table);
        assert_eq!(element.classes(), ["flora-ui-table"]);
        assert!(element.attrs().is_empty());
        assert!(element.node_id().is_some());

        let children = element.children();
        assert_eq!(children.len(), 3, "caption + thead + tbody");
        let RenderNode::Element(caption) = &children[0] else {
            panic!("caption first")
        };
        assert_eq!(caption.tag(), Tag::Caption);
        assert_eq!(caption.classes(), ["flora-ui-table__caption"]);
        assert_eq!(
            caption.children(),
            [RenderNode::Text("Members".to_string())]
        );

        let RenderNode::Element(thead) = &children[1] else {
            panic!("thead second")
        };
        assert_eq!(thead.tag(), Tag::TableHead);
        let [RenderNode::Element(head_row)] = thead.children() else {
            panic!("head row")
        };
        assert_eq!(head_row.tag(), Tag::TableRow);
        let head_cells = head_row.children();
        assert_eq!(head_cells.len(), 3);
        for (cell, label) in head_cells.iter().zip(["Name", "Role", "Note"]) {
            let RenderNode::Element(cell) = cell else {
                panic!("head cell")
            };
            assert_eq!(cell.tag(), Tag::TableHeader);
            assert_eq!(cell.classes(), ["flora-ui-table__head"]);
            assert_eq!(cell.attrs(), [("scope".to_string(), "col".to_string())]);
            assert_eq!(cell.children(), [RenderNode::Text(label.to_string())]);
        }

        let RenderNode::Element(tbody) = &children[2] else {
            panic!("tbody third")
        };
        assert_eq!(tbody.tag(), Tag::TableBody);
        let body_rows = tbody.children();
        assert_eq!(body_rows.len(), 2);
        let RenderNode::Element(first_row) = &body_rows[0] else {
            panic!("first row")
        };
        assert_eq!(first_row.tag(), Tag::TableRow);
        let cells = first_row.children();
        assert_eq!(cells.len(), 3);
        let RenderNode::Element(first_cell) = &cells[0] else {
            panic!("first cell")
        };
        assert_eq!(first_cell.tag(), Tag::TableCell);
        assert_eq!(first_cell.classes(), ["flora-ui-table__cell"]);
        assert_eq!(first_cell.children(), [RenderNode::Text("Ada".to_string())]);
        let RenderNode::Element(empty_cell) = &cells[2] else {
            panic!("empty cell")
        };
        assert_eq!(empty_cell.children(), [RenderNode::Text(String::new())]);
    }

    #[test]
    fn table_requires_caption_columns_and_matching_rows() {
        for caption in ["", "   "] {
            assert!(
                matches!(
                    table(&TableProps::new(caption)),
                    Err(ComponentError::InvalidTable(message)) if message == "caption is required"
                ),
                "{caption:?}"
            );
        }

        let mut no_columns = TableProps::new("Members");
        no_columns.rows = vec![TableRow::new(Vec::new())];
        assert!(matches!(
            table(&no_columns),
            Err(ComponentError::InvalidTable(message)) if message == "columns are required"
        ));

        let mut blank_column = TableProps::new("Members");
        blank_column.columns = vec![TableColumn::new("Name"), TableColumn::new("  ")];
        assert!(matches!(
            table(&blank_column),
            Err(ComponentError::InvalidTable(message)) if message == "column label is required"
        ));

        let mut mismatch = TableProps::new("Members");
        mismatch.columns = vec![TableColumn::new("Name"), TableColumn::new("Role")];
        mismatch.rows = vec![TableRow::new(vec!["Ada".to_string()])];
        assert!(matches!(
            table(&mismatch),
            Err(ComponentError::InvalidTable(message)) if message == "row cell count mismatch"
        ));

        let mut empty_cell = TableProps::new("Members");
        empty_cell.columns = vec![TableColumn::new("Name")];
        empty_cell.rows = vec![TableRow::new(vec![String::new()])];
        assert!(table(&empty_cell).is_ok(), "empty cell strings are allowed");
    }

    #[test]
    fn breadcrumbs_require_label_items_and_usable_links() {
        assert!(matches!(
            breadcrumbs(&BreadcrumbsProps::new("   ")),
            Err(ComponentError::InvalidBreadcrumbs(_))
        ));

        assert!(matches!(
            breadcrumbs(&BreadcrumbsProps::new("Path")),
            Err(ComponentError::InvalidBreadcrumbs(_))
        ));

        let mut blank_item = BreadcrumbsProps::new("Path");
        blank_item.items = vec![BreadcrumbItem::link("/docs", "  ")];
        assert!(matches!(
            breadcrumbs(&blank_item),
            Err(ComponentError::InvalidBreadcrumbs(_))
        ));

        let mut mid_current = BreadcrumbsProps::new("Path");
        mid_current.items = vec![
            BreadcrumbItem::current("Here"),
            BreadcrumbItem::link("/next", "Next"),
        ];
        assert!(matches!(
            breadcrumbs(&mid_current),
            Err(ComponentError::InvalidBreadcrumbs(_))
        ));
    }

    #[test]
    fn breadcrumbs_render_links_and_current_page() {
        let mut props = BreadcrumbsProps::new(" Docs path ");
        props.items = vec![
            BreadcrumbItem::link(" /docs ", " Docs "),
            BreadcrumbItem::link("/docs/ui", "UI"),
            BreadcrumbItem::current(" Breadcrumbs "),
        ];
        props.node_id = Some(NodeId::from_domain_key("breadcrumbs", "docs", 0));
        let element = breadcrumbs(&props).expect("breadcrumbs");
        assert_eq!(element.tag(), Tag::Nav);
        assert_eq!(element.classes(), ["flora-ui-breadcrumbs"]);
        assert_eq!(
            element.attrs(),
            [("aria-label".to_string(), "Docs path".to_string())]
        );
        assert!(element.node_id().is_some());

        let [RenderNode::Element(list)] = element.children() else {
            panic!("single list")
        };
        assert_eq!(list.tag(), Tag::OrderedList);
        assert_eq!(list.classes(), ["flora-ui-breadcrumbs__list"]);
        let children = list.children();
        assert_eq!(children.len(), 3);

        let RenderNode::Element(first) = &children[0] else {
            panic!("first item")
        };
        assert_eq!(first.tag(), Tag::ListItem);
        assert_eq!(first.classes(), ["flora-ui-breadcrumbs__item"]);
        let [RenderNode::Element(first_link)] = first.children() else {
            panic!("first link")
        };
        assert_eq!(first_link.tag(), Tag::Anchor);
        assert_eq!(first_link.classes(), ["flora-ui-breadcrumbs__link"]);
        assert_eq!(
            first_link.attrs(),
            [("href".to_string(), "/docs".to_string())]
        );
        assert_eq!(
            first_link.children(),
            [RenderNode::Text("Docs".to_string())]
        );

        let RenderNode::Element(last) = &children[2] else {
            panic!("last item")
        };
        let [RenderNode::Element(current)] = last.children() else {
            panic!("current")
        };
        assert_eq!(current.tag(), Tag::Span);
        assert_eq!(current.classes(), ["flora-ui-breadcrumbs__current"]);
        assert_eq!(
            current.attrs(),
            [("aria-current".to_string(), "page".to_string())]
        );
        assert_eq!(
            current.children(),
            [RenderNode::Text("Breadcrumbs".to_string())]
        );

        let mut linked_last = BreadcrumbsProps::new("Path");
        linked_last.items = vec![
            BreadcrumbItem::link("/a", "A"),
            BreadcrumbItem::link("/b", "B"),
        ];
        let element = breadcrumbs(&linked_last).expect("linked last");
        let [RenderNode::Element(list)] = element.children() else {
            panic!("single list")
        };
        let children = list.children();
        let RenderNode::Element(last) = &children[1] else {
            panic!("last item")
        };
        let [RenderNode::Element(last_link)] = last.children() else {
            panic!("last link")
        };
        assert_eq!(last_link.tag(), Tag::Anchor);
        assert_eq!(last_link.attrs(), [("href".to_string(), "/b".to_string())]);
    }

    #[test]
    fn progress_requires_label_and_valid_value() {
        for label in ["", "   "] {
            assert!(
                matches!(
                    progress(&ProgressProps::new(label)),
                    Err(ComponentError::InvalidProgress(_))
                ),
                "{label:?}"
            );
        }

        let mut too_high = ProgressProps::new("Upload");
        too_high.value = Some(101);
        assert!(matches!(
            progress(&too_high),
            Err(ComponentError::InvalidProgress(_))
        ));

        for value in [0, 100] {
            let mut props = ProgressProps::new("Upload");
            props.value = Some(value);
            let element = progress(&props).expect("boundary value");
            assert_eq!(element.tag(), Tag::Progress);
            assert!(
                element
                    .attrs()
                    .contains(&("value".to_string(), value.to_string())),
                "{value}"
            );
            assert_eq!(
                element.children(),
                [RenderNode::Text(format!("{value}%"))],
                "{value}"
            );
        }
    }

    #[test]
    fn progress_renders_determinate_and_indeterminate_states() {
        let mut props = ProgressProps::new("  Upload progress  ");
        props.value = Some(42);
        props.node_id = Some(NodeId::from_domain_key("progress", "upload", 0));
        let element = progress(&props).expect("determinate progress");
        assert_eq!(element.tag(), Tag::Progress);
        assert_eq!(element.classes(), ["flora-ui-progress"]);
        assert_eq!(
            element.attrs(),
            [
                ("aria-label".to_string(), "Upload progress".to_string()),
                ("value".to_string(), "42".to_string()),
                ("max".to_string(), "100".to_string()),
            ]
        );
        assert_eq!(element.children(), [RenderNode::Text("42%".to_string())]);
        assert!(element.node_id().is_some());

        let indeterminate =
            progress(&ProgressProps::new(" Upload progress ")).expect("indeterminate progress");
        assert_eq!(indeterminate.tag(), Tag::Progress);
        assert_eq!(indeterminate.classes(), ["flora-ui-progress"]);
        assert_eq!(
            indeterminate.attrs(),
            [("aria-label".to_string(), "Upload progress".to_string())]
        );
        assert!(
            indeterminate.children().is_empty(),
            "indeterminate progress renders no fallback text"
        );
        assert!(indeterminate.node_id().is_none());
    }

    #[test]
    fn tabs_render_list_roles_and_active_state() {
        let mut props = TabsProps::new(
            " Inbox tabs ",
            vec![
                TabItem::new(" tab-unread ", " Unread "),
                TabItem::new("tab-all", "All").with_controls(" panel-all "),
                TabItem::new("tab-archived", "Archived"),
            ],
            1,
        );
        props.node_id = Some(NodeId::from_domain_key("tabs", "inbox", 0));
        let element = tabs(&props).expect("tabs");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-tabs"]);
        assert!(element.attrs().is_empty());
        assert!(element.node_id().is_some());

        let [RenderNode::Element(list)] = element.children() else {
            panic!("tabs list")
        };
        assert_eq!(list.tag(), Tag::Div);
        assert_eq!(list.classes(), ["flora-ui-tabs__list"]);
        assert_eq!(
            list.attrs(),
            [
                ("role".to_string(), "tablist".to_string()),
                ("aria-label".to_string(), "Inbox tabs".to_string()),
            ]
        );

        let tab_nodes = list.children();
        assert_eq!(tab_nodes.len(), 3);
        let expected = [
            ("tab-unread", "Unread", false, None),
            ("tab-all", "All", true, Some("panel-all")),
            ("tab-archived", "Archived", false, None),
        ];
        for (node, (id, label, active, controls)) in tab_nodes.iter().zip(expected) {
            let RenderNode::Element(tab) = node else {
                panic!("tab button")
            };
            assert_eq!(tab.tag(), Tag::Button);
            if active {
                assert_eq!(
                    tab.classes(),
                    ["flora-ui-tabs__tab", "flora-ui-tabs__tab--active"]
                );
            } else {
                assert_eq!(tab.classes(), ["flora-ui-tabs__tab"]);
            }
            let mut attrs = vec![
                ("type".to_string(), "button".to_string()),
                ("role".to_string(), "tab".to_string()),
                ("id".to_string(), id.to_string()),
                (
                    "aria-selected".to_string(),
                    if active { "true" } else { "false" }.to_string(),
                ),
            ];
            if let Some(controls) = controls {
                attrs.push(("aria-controls".to_string(), controls.to_string()));
            }
            assert_eq!(tab.attrs(), attrs.as_slice(), "{id}");
            assert_eq!(tab.children(), [RenderNode::Text(label.to_string())]);
            assert!(
                !tab.attrs().iter().any(|(name, _)| name == "tabindex"),
                "the spec emits no roving tabindex for {id}"
            );
        }
    }

    #[test]
    fn tabs_reject_invalid_configuration() {
        for label in ["", "   "] {
            assert!(
                matches!(
                    tabs(&TabsProps::new(label, vec![TabItem::new("tab-a", "A")], 0)),
                    Err(ComponentError::InvalidTabs(message)) if message == "label is required"
                ),
                "{label:?}"
            );
        }

        assert!(matches!(
            tabs(&TabsProps::new("Tabs", Vec::new(), 0)),
            Err(ComponentError::InvalidTabs(message)) if message == "at least one item is required"
        ));

        assert!(matches!(
            tabs(&TabsProps::new("Tabs", vec![TabItem::new("tab-a", "A")], 1)),
            Err(ComponentError::InvalidTabs(message)) if message == "active index is out of range"
        ));

        for id in ["", "   ", "1tab", "tab a", "tab!"] {
            assert!(
                matches!(
                    tabs(&TabsProps::new("Tabs", vec![TabItem::new(id, "A")], 0)),
                    Err(ComponentError::InvalidTabs(message))
                        if message == "tab id must be a safe HTML identifier"
                ),
                "{id:?}"
            );
        }

        assert!(matches!(
            tabs(&TabsProps::new("Tabs", vec![TabItem::new("tab-a", "  ")], 0)),
            Err(ComponentError::InvalidTabs(message)) if message == "tab label is required"
        ));

        assert!(matches!(
            tabs(&TabsProps::new(
                "Tabs",
                vec![TabItem::new("tab-a", "A"), TabItem::new(" tab-a ", "B")],
                0,
            )),
            Err(ComponentError::InvalidTabs(message)) if message == "tab ids must be unique"
        ));

        for controls in ["", "   ", "panel one"] {
            assert!(
                matches!(
                    tabs(&TabsProps::new(
                        "Tabs",
                        vec![TabItem::new("tab-a", "A").with_controls(controls)],
                        0,
                    )),
                    Err(ComponentError::InvalidTabs(message))
                        if message == "tab controls must be a safe HTML identifier"
                ),
                "{controls:?}"
            );
        }
    }

    #[test]
    fn tooltip_renders_role_id_and_text() {
        let mut props = TooltipProps::new(" tooltip-save ", " Saves the draft ");
        props.node_id = Some(NodeId::from_domain_key("tooltip", "save", 0));
        let element = tooltip(&props).expect("tooltip");
        assert_eq!(element.tag(), Tag::Span);
        assert_eq!(element.classes(), ["flora-ui-tooltip"]);
        assert_eq!(
            element.attrs(),
            [
                ("role".to_string(), "tooltip".to_string()),
                ("id".to_string(), "tooltip-save".to_string()),
            ]
        );
        assert_eq!(
            element.children(),
            [RenderNode::Text("Saves the draft".to_string())]
        );
        assert!(element.node_id().is_some());

        let bare = tooltip(&TooltipProps::new("tooltip-save", "Saves")).expect("bare tooltip");
        assert!(bare.node_id().is_none());
    }

    #[test]
    fn tooltip_rejects_invalid_id_and_blank_text() {
        for id in ["", "   ", "1-tooltip", "tooltip id"] {
            assert!(
                matches!(
                    tooltip(&TooltipProps::new(id, "Text")),
                    Err(ComponentError::InvalidTooltip(message))
                        if message == "id must be a safe HTML identifier"
                ),
                "{id:?}"
            );
        }

        for text in ["", "   "] {
            assert!(
                matches!(
                    tooltip(&TooltipProps::new("tooltip-save", text)),
                    Err(ComponentError::InvalidTooltip(message)) if message == "text is required"
                ),
                "{text:?}"
            );
        }
    }

    #[test]
    fn dialog_renders_label_title_body_and_modal_state() {
        let mut props = DialogProps::new(" Confirm deletion ", " This cannot be undone. ");
        props.title = Some(" Delete account ".to_string());
        props.node_id = Some(NodeId::from_domain_key("dialog", "delete", 0));
        let element = dialog(&props).expect("dialog");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-dialog"]);
        assert_eq!(
            element.attrs(),
            [
                ("role".to_string(), "dialog".to_string()),
                ("aria-label".to_string(), "Confirm deletion".to_string()),
                ("aria-modal".to_string(), "true".to_string()),
            ]
        );
        assert_eq!(
            element.children(),
            [
                RenderNode::Element(
                    Element::new(Tag::Paragraph)
                        .class("flora-ui-dialog__title")
                        .expect("title class")
                        .text("Delete account"),
                ),
                RenderNode::Element(
                    Element::new(Tag::Paragraph)
                        .class("flora-ui-dialog__body")
                        .expect("body class")
                        .text("This cannot be undone."),
                ),
            ]
        );
        assert!(element.node_id().is_some());

        let mut bare = DialogProps::new("Settings", "Section body");
        bare.modal = false;
        let element = dialog(&bare).expect("bare dialog");
        assert_eq!(
            element.attrs(),
            [
                ("role".to_string(), "dialog".to_string()),
                ("aria-label".to_string(), "Settings".to_string()),
            ],
            "a non-modal dialog never emits aria-modal"
        );
        assert_eq!(
            element.children(),
            [RenderNode::Element(
                Element::new(Tag::Paragraph)
                    .class("flora-ui-dialog__body")
                    .expect("body class")
                    .text("Section body"),
            )]
        );
        assert!(element.node_id().is_none());
    }

    #[test]
    fn dialog_rejects_blank_label_body_and_title() {
        for label in ["", "   "] {
            assert!(
                matches!(
                    dialog(&DialogProps::new(label, "Body")),
                    Err(ComponentError::InvalidDialog(message)) if message == "label is required"
                ),
                "{label:?}"
            );
        }

        for body in ["", "   "] {
            assert!(
                matches!(
                    dialog(&DialogProps::new("Dialog", body)),
                    Err(ComponentError::InvalidDialog(message)) if message == "body is required"
                ),
                "{body:?}"
            );
        }

        for title in ["", "   "] {
            let mut props = DialogProps::new("Dialog", "Body");
            props.title = Some(title.to_string());
            assert!(
                matches!(
                    dialog(&props),
                    Err(ComponentError::InvalidDialog(message))
                        if message == "title must not be blank"
                ),
                "{title:?}"
            );
        }
    }

    #[test]
    fn menu_renders_roles_and_danger_items_without_tabindex() {
        let mut props = MenuProps::new(
            " Account actions ",
            vec![
                MenuItem::new(" Open profile "),
                MenuItem::new(" Delete account ").danger(),
            ],
        );
        props.node_id = Some(NodeId::from_domain_key("menu", "account", 0));
        let element = menu(&props).expect("menu");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-menu"]);
        assert_eq!(
            element.attrs(),
            [
                ("role".to_string(), "menu".to_string()),
                ("aria-label".to_string(), "Account actions".to_string()),
            ]
        );

        let [RenderNode::Element(plain), RenderNode::Element(danger)] = element.children() else {
            panic!("menu items")
        };
        assert_eq!(plain.tag(), Tag::Button);
        assert_eq!(plain.classes(), ["flora-ui-menu__item"]);
        assert_eq!(
            plain.attrs(),
            [
                ("type".to_string(), "button".to_string()),
                ("role".to_string(), "menuitem".to_string()),
            ]
        );
        assert_eq!(
            plain.children(),
            [RenderNode::Text("Open profile".to_string())]
        );
        assert_eq!(danger.tag(), Tag::Button);
        assert_eq!(
            danger.classes(),
            ["flora-ui-menu__item", "flora-ui-menu__item--danger"]
        );
        assert_eq!(danger.attrs(), plain.attrs());
        assert_eq!(
            danger.children(),
            [RenderNode::Text("Delete account".to_string())]
        );
        assert!(
            plain
                .attrs()
                .iter()
                .chain(danger.attrs())
                .all(|(name, _)| name != "tabindex"),
            "the spec emits no roving tabindex for menu items"
        );
        assert!(element.node_id().is_some());

        let bare = menu(&MenuProps::new("Actions", vec![MenuItem::new("Open")])).expect("bare");
        assert!(bare.node_id().is_none());
    }

    #[test]
    fn menu_rejects_blank_label_empty_items_and_blank_item_label() {
        for label in ["", "   "] {
            assert!(
                matches!(
                    menu(&MenuProps::new(label, vec![MenuItem::new("Open")])),
                    Err(ComponentError::InvalidMenu(message)) if message == "label is required"
                ),
                "{label:?}"
            );
        }

        assert!(matches!(
            menu(&MenuProps::new("Actions", Vec::new())),
            Err(ComponentError::InvalidMenu(message)) if message == "at least one item is required"
        ));

        for label in ["", "   "] {
            assert!(
                matches!(
                    menu(&MenuProps::new("Actions", vec![MenuItem::new(label)])),
                    Err(ComponentError::InvalidMenu(message))
                        if message == "menu item label is required"
                ),
                "{label:?}"
            );
        }
    }

    #[test]
    fn radio_group_renders_rows_and_single_checked_state() {
        let mut express = RadioOption::new(" delivery-express ", " express ", " Express ");
        express.checked = true;
        let mut props = RadioGroupProps::new(
            " Delivery speed ",
            "delivery",
            vec![
                RadioOption::new(" delivery-standard ", " standard ", " Standard "),
                express,
            ],
        );
        props.node_id = Some(NodeId::from_domain_key("radio", "delivery", 0));
        let element = radio_group(&props).expect("radio group");
        assert_eq!(element.tag(), Tag::Div);
        assert_eq!(element.classes(), ["flora-ui-radio-group"]);
        assert_eq!(
            element.attrs(),
            [
                ("role".to_string(), "radiogroup".to_string()),
                ("aria-label".to_string(), "Delivery speed".to_string()),
            ]
        );
        assert_eq!(element.children().len(), 2);

        let expected = [
            ("delivery-standard", "standard", "Standard", false),
            ("delivery-express", "express", "Express", true),
        ];
        for (node, (id, value, label, checked)) in element.children().iter().zip(expected) {
            let RenderNode::Element(row) = node else {
                panic!("radio row")
            };
            assert_eq!(row.tag(), Tag::Div);
            assert_eq!(row.classes(), ["flora-ui-radio-row"]);
            let [RenderNode::Element(input), RenderNode::Element(input_label)] = row.children()
            else {
                panic!("radio row parts")
            };
            assert_eq!(input.tag(), Tag::Input);
            assert_eq!(input.classes(), ["flora-ui-radio"]);
            let mut attrs = vec![
                ("type".to_string(), "radio".to_string()),
                ("id".to_string(), id.to_string()),
                ("name".to_string(), "delivery".to_string()),
                ("value".to_string(), value.to_string()),
            ];
            if checked {
                attrs.push(("checked".to_string(), String::new()));
            }
            assert_eq!(input.attrs(), attrs.as_slice(), "{id}");
            assert_eq!(input_label.tag(), Tag::Label);
            assert_eq!(input_label.classes(), ["flora-ui-radio__label"]);
            assert_eq!(input_label.attrs(), [("for".to_string(), id.to_string())]);
            assert_eq!(
                input_label.children(),
                [RenderNode::Text(label.to_string())]
            );
        }
        assert!(element.node_id().is_some());

        let bare = radio_group(&RadioGroupProps::new(
            "Speed",
            "speed",
            vec![RadioOption::new("speed-slow", "slow", "Slow")],
        ))
        .expect("bare radio group");
        assert!(bare.node_id().is_none());
    }

    #[test]
    fn radio_group_rejects_invalid_configuration() {
        let option = || RadioOption::new("speed-slow", "slow", "Slow");

        for label in ["", "   "] {
            assert!(
                matches!(
                    radio_group(&RadioGroupProps::new(label, "speed", vec![option()])),
                    Err(ComponentError::InvalidRadioGroup(message))
                        if message == "label is required"
                ),
                "{label:?}"
            );
        }

        for name in ["", "   ", "1speed", "two words"] {
            assert!(
                matches!(
                    radio_group(&RadioGroupProps::new("Speed", name, vec![option()])),
                    Err(ComponentError::InvalidRadioGroup(message))
                        if message == "name must be a safe HTML identifier"
                ),
                "{name:?}"
            );
        }

        assert!(matches!(
            radio_group(&RadioGroupProps::new("Speed", "speed", Vec::new())),
            Err(ComponentError::InvalidRadioGroup(message))
                if message == "at least one option is required"
        ));

        for id in ["", "   ", "1speed", "speed slow"] {
            assert!(
                matches!(
                    radio_group(&RadioGroupProps::new(
                        "Speed",
                        "speed",
                        vec![RadioOption::new(id, "slow", "Slow")],
                    )),
                    Err(ComponentError::InvalidRadioGroup(message))
                        if message == "option id must be a safe HTML identifier"
                ),
                "{id:?}"
            );
        }

        assert!(matches!(
            radio_group(&RadioGroupProps::new(
                "Speed",
                "speed",
                vec![
                    RadioOption::new("speed-slow", "slow", "Slow"),
                    RadioOption::new(" speed-slow ", "fast", "Fast"),
                ],
            )),
            Err(ComponentError::InvalidRadioGroup(message)) if message == "option ids must be unique"
        ));

        for value in ["", "   "] {
            assert!(
                matches!(
                    radio_group(&RadioGroupProps::new(
                        "Speed",
                        "speed",
                        vec![RadioOption::new("speed-slow", value, "Slow")],
                    )),
                    Err(ComponentError::InvalidRadioGroup(message))
                        if message == "option value is required"
                ),
                "{value:?}"
            );
        }

        for label in ["", "   "] {
            assert!(
                matches!(
                    radio_group(&RadioGroupProps::new(
                        "Speed",
                        "speed",
                        vec![RadioOption::new("speed-slow", "slow", label)],
                    )),
                    Err(ComponentError::InvalidRadioGroup(message))
                        if message == "option label is required"
                ),
                "{label:?}"
            );
        }

        let mut first = RadioOption::new("speed-slow", "slow", "Slow");
        first.checked = true;
        let mut second = RadioOption::new("speed-fast", "fast", "Fast");
        second.checked = true;
        assert!(matches!(
            radio_group(&RadioGroupProps::new("Speed", "speed", vec![first, second])),
            Err(ComponentError::InvalidRadioGroup(message))
                if message == "at most one option may be checked"
        ));
    }

    #[test]
    fn switch_renders_input_track_and_label() {
        let mut props = SwitchProps::new(" Notifications ", "notifications");
        props.node_id = Some(NodeId::from_domain_key("switch", "notifications", 0));
        let element = switch(&props).expect("switch");
        assert_eq!(element.tag(), Tag::Label);
        assert_eq!(element.classes(), ["flora-ui-switch"]);
        assert!(element.attrs().is_empty());
        assert!(element.node_id().is_some());

        let children = element.children();
        assert_eq!(children.len(), 3, "input + track + label");
        let RenderNode::Element(input) = &children[0] else {
            panic!("input first")
        };
        assert_eq!(input.tag(), Tag::Input);
        assert_eq!(input.classes(), ["flora-ui-switch__input"]);
        assert_eq!(
            input.attrs(),
            [
                ("type".to_string(), "checkbox".to_string()),
                ("role".to_string(), "switch".to_string()),
                ("name".to_string(), "notifications".to_string()),
            ]
        );
        assert!(input.children().is_empty());

        let RenderNode::Element(track) = &children[1] else {
            panic!("track second")
        };
        assert_eq!(track.tag(), Tag::Span);
        assert_eq!(track.classes(), ["flora-ui-switch__track"]);
        assert_eq!(
            track.attrs(),
            [("aria-hidden".to_string(), "true".to_string())]
        );
        assert!(track.children().is_empty());

        let RenderNode::Element(label) = &children[2] else {
            panic!("label third")
        };
        assert_eq!(label.tag(), Tag::Span);
        assert_eq!(label.classes(), ["flora-ui-switch__label"]);
        assert_eq!(
            label.children(),
            [RenderNode::Text("Notifications".to_string())]
        );

        props.checked = true;
        let checked = switch(&props).expect("checked switch");
        let RenderNode::Element(input) = &checked.children()[0] else {
            panic!("checked input")
        };
        assert!(
            input
                .attrs()
                .contains(&("checked".to_string(), String::new()))
        );
        assert!(
            !input.attrs().iter().any(|(name, _)| name == "tabindex"),
            "switch emits no tabindex"
        );
        assert!(
            !input.attrs().iter().any(|(name, _)| name == "style"),
            "switch emits no inline style"
        );
    }

    #[test]
    fn switch_rejects_blank_label_and_unsafe_name() {
        for label in ["", "   "] {
            assert!(
                matches!(
                    switch(&SwitchProps::new(label, "notifications")),
                    Err(ComponentError::InvalidSwitch(message)) if message == "label is required"
                ),
                "{label:?}"
            );
        }
        for name in ["", "   ", "1notifications", "two words"] {
            assert!(
                matches!(
                    switch(&SwitchProps::new("Notifications", name)),
                    Err(ComponentError::InvalidSwitch(message))
                        if message == "name must be a safe HTML identifier"
                ),
                "{name:?}"
            );
        }
    }

    #[test]
    fn toast_maps_tone_to_role_and_renders_message() {
        for (tone, role) in [
            (ToastTone::Info, "status"),
            (ToastTone::Success, "status"),
            (ToastTone::Warning, "alert"),
            (ToastTone::Error, "alert"),
        ] {
            let props = ToastProps::new(tone, "Body");
            let element = toast(&props).expect("toast");
            assert_eq!(element.tag(), Tag::Div);
            assert_eq!(element.classes()[0], "flora-ui-toast");
            assert_eq!(
                element.classes()[1],
                format!("flora-ui-toast--{}", tone.modifier())
            );
            assert!(
                element
                    .attrs()
                    .contains(&("role".to_string(), role.to_string())),
                "{tone:?}"
            );
        }
    }

    #[test]
    fn toast_renders_optional_title_and_hydration_id() {
        let mut props = ToastProps::new(ToastTone::Success, "  Draft saved.  ");
        let element = toast(&props).expect("toast");
        let [RenderNode::Element(message)] = element.children() else {
            panic!("message only")
        };
        assert_eq!(message.tag(), Tag::Paragraph);
        assert_eq!(message.classes(), ["flora-ui-toast__message"]);
        assert_eq!(
            message.children(),
            [RenderNode::Text("Draft saved.".to_string())]
        );
        assert!(element.node_id().is_none());

        props = props.with_title("  Saved  ");
        props.node_id = Some(NodeId::from_domain_key("toast", "draft", 0));
        let element = toast(&props).expect("titled toast");
        assert!(element.node_id().is_some());
        let children = element.children();
        assert_eq!(children.len(), 2, "title + message");
        let RenderNode::Element(title) = &children[0] else {
            panic!("title first")
        };
        assert_eq!(title.tag(), Tag::Paragraph);
        assert_eq!(title.classes(), ["flora-ui-toast__title"]);
        assert_eq!(title.children(), [RenderNode::Text("Saved".to_string())]);
        let RenderNode::Element(message) = &children[1] else {
            panic!("message second")
        };
        assert_eq!(message.classes(), ["flora-ui-toast__message"]);
    }

    #[test]
    fn toast_rejects_blank_message_and_title() {
        for message in ["", "   "] {
            assert!(
                matches!(
                    toast(&ToastProps::new(ToastTone::Info, message)),
                    Err(ComponentError::InvalidToast(reason)) if reason == "message is required"
                ),
                "{message:?}"
            );
        }
        for title in ["", "   "] {
            let props = ToastProps::new(ToastTone::Info, "Body").with_title(title);
            assert!(
                matches!(
                    toast(&props),
                    Err(ComponentError::InvalidToast(reason)) if reason == "title must not be blank"
                ),
                "{title:?}"
            );
        }
    }
}
