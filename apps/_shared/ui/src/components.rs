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
.flora-ui-field__hint { margin: 0; color: var(--flora-text-secondary); }
.flora-ui-field__error { margin: 0; color: var(--flora-signal); }
.flora-ui-form__actions { display: flex; flex-wrap: wrap; gap: var(--flora-grid-step-fine); }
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

/// Builds one form field: label, input, optional hint and error.
///
/// # Errors
///
/// Returns [`ComponentError::InvalidFieldIdentifier`] when `id`/`name` is not a
/// safe HTML identifier, or [`ComponentError::Render`] when an attribute is
/// rejected by the element contract.
pub fn field(props: &FieldProps) -> Result<Element, ComponentError> {
    for value in [&props.id, &props.name] {
        if !valid_field_identifier(value) {
            return Err(ComponentError::InvalidFieldIdentifier(value.clone()));
        }
    }
    let mut described_by = Vec::new();
    if props.hint.is_some() {
        described_by.push(format!("{}-hint", props.id));
    }
    if props.error.is_some() {
        described_by.push(format!("{}-error", props.id));
    }

    let label = Element::new(Tag::Label)
        .class("flora-ui-field__label")?
        .attr("for", props.id.as_str())?
        .text(props.label.clone());

    let mut input = Element::new(Tag::Input)
        .class("flora-ui-input")?
        .attr("id", props.id.as_str())?
        .attr("name", props.name.as_str())?
        .attr("type", props.kind.as_str())?;
    if props.error.is_some() {
        input = input.class("flora-ui-input--invalid")?;
        input = input.attr("aria-invalid", "true")?;
    }
    if !described_by.is_empty() {
        input = input.attr("aria-describedby", described_by.join(" "))?;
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

    let mut wrapper = Element::new(Tag::Div)
        .class("flora-ui-field")?
        .child(label)
        .child(input);
    if let Some(hint) = &props.hint {
        wrapper = wrapper.child(
            Element::new(Tag::Paragraph)
                .class("flora-ui-field__hint")?
                .attr("id", format!("{}-hint", props.id))?
                .text(hint.clone()),
        );
    }
    if let Some(error) = &props.error {
        wrapper = wrapper.child(
            Element::new(Tag::Paragraph)
                .class("flora-ui-field__error")?
                .attr("id", format!("{}-error", props.id))?
                .attr("role", "alert")?
                .text(error.clone()),
        );
    }
    if let Some(node_id) = props.node_id {
        wrapper = wrapper.hydration_root(node_id);
    }
    Ok(wrapper)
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
}
