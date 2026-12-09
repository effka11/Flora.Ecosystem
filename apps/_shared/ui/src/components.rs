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
/// Returns [`ComponentError`] when the element contract rejects a class or the
/// optional accessible name.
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
}
