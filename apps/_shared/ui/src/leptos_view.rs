#![forbid(unsafe_code)]
//! Leptos view layer for the `flora-ui` component specs (P4-1b).
//!
//! The module is feature-gated: the shell builds with `leptos-ssr`, the P5-3
//! `wasm-entry` with `leptos-hydrate`. The framework-agnostic component specs
//! remain available for the P5-1 renderer until the hydration route group
//! replaces it.

use leptos::prelude::*;
use view_id::NodeId;

use crate::{
    ButtonType, ButtonVariant, FormMethod, Heading, InputType, LinkVariant, ListKind,
    StackDirection, StackGap, TextTone,
};

/// Accent-filled or secondary button.
#[component]
pub fn Button(
    #[prop(into)] label: String,
    #[prop(default = ButtonVariant::Primary)] variant: ButtonVariant,
    #[prop(default = ButtonType::Button)] button_type: ButtonType,
    #[prop(default = false)] disabled: bool,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    let class = format!("flora-ui-button flora-ui-button--{}", variant.modifier());
    let data_id = node_id.map(NodeId::dom_attr);
    view! {
        <button class=class type=button_type.as_str() disabled=disabled data-flora-id=data_id>{label}</button>
    }
}

/// Token-driven text with an optional heading level and extra page class.
#[component]
pub fn Text(
    #[prop(into)] content: String,
    #[prop(default = TextTone::Primary)] tone: TextTone,
    #[prop(default = None)] heading: Option<Heading>,
    #[prop(into, default = String::new())] class: String,
) -> impl IntoView {
    let mut base = format!("flora-ui-text flora-ui-text--{}", tone.modifier());
    if !class.is_empty() {
        base.push(' ');
        base.push_str(&class);
    }
    match heading {
        None => view! { <p class=base>{content}</p> }.into_any(),
        Some(Heading::H1) => view! { <h1 class=base>{content}</h1> }.into_any(),
        Some(Heading::H2) => view! { <h2 class=base>{content}</h2> }.into_any(),
        Some(Heading::H3) => view! { <h3 class=base>{content}</h3> }.into_any(),
    }
}

/// Inline, navigation or brand link.
#[component]
pub fn Link(
    #[prop(into)] href: String,
    #[prop(into)] label: String,
    #[prop(default = LinkVariant::Inline)] variant: LinkVariant,
    #[prop(default = false)] current: bool,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    let mut class = String::from("flora-ui-link");
    if variant != LinkVariant::Inline {
        class.push_str(" flora-ui-link--");
        class.push_str(variant.modifier());
    }
    let data_id = node_id.map(NodeId::dom_attr);
    let aria_current = current.then_some("page");
    view! {
        <a class=class href=href aria-current=aria_current data-flora-id=data_id>{label}</a>
    }
}

/// Token-driven card surface.
#[component]
pub fn Card(#[prop(default = None)] node_id: Option<NodeId>, children: Children) -> impl IntoView {
    let data_id = node_id.map(NodeId::dom_attr);
    view! { <section class="flora-ui-card" data-flora-id=data_id>{children()}</section> }
}

/// Vertical or horizontal token-gap stack.
#[component]
pub fn Stack(
    #[prop(default = StackDirection::Vertical)] direction: StackDirection,
    #[prop(default = StackGap::None)] gap: StackGap,
    #[prop(default = None)] node_id: Option<NodeId>,
    children: Children,
) -> impl IntoView {
    let mut classes = vec!["flora-ui-stack"];
    if direction == StackDirection::Horizontal {
        classes.push("flora-ui-stack--horizontal");
    }
    match gap {
        StackGap::None => {}
        StackGap::Fine => classes.push("flora-ui-stack--gap-fine"),
        StackGap::Grid => classes.push("flora-ui-stack--gap-grid"),
    }
    let class = classes.join(" ");
    let data_id = node_id.map(NodeId::dom_attr);
    let children = children();
    view! { <div class=class data-flora-id=data_id>{children}</div> }
}

/// Ordered or unordered list.
#[component]
pub fn List(
    #[prop(default = ListKind::Unordered)] kind: ListKind,
    #[prop(default = None)] aria_label: Option<String>,
    #[prop(default = false)] plain: bool,
    #[prop(into, default = String::new())] class: String,
    #[prop(default = None)] node_id: Option<NodeId>,
    children: Children,
) -> impl IntoView {
    let mut classes = vec!["flora-ui-list"];
    if plain {
        classes.push("flora-ui-list--plain");
    }
    if !class.is_empty() {
        classes.push(&class);
    }
    let class = classes.join(" ");
    let data_id = node_id.map(NodeId::dom_attr);
    let children = children();
    match kind {
        ListKind::Unordered => view! {
            <ul class=class aria-label=aria_label data-flora-id=data_id>{children}</ul>
        }
        .into_any(),
        ListKind::Ordered => view! {
            <ol class=class aria-label=aria_label data-flora-id=data_id>{children}</ol>
        }
        .into_any(),
    }
}

/// One list item.
#[component]
pub fn ListItem(children: Children) -> impl IntoView {
    view! { <li class="flora-ui-list-item">{children()}</li> }
}

/// One form field: label, input, optional hint and error.
#[component]
#[allow(clippy::too_many_arguments)]
pub fn Field(
    #[prop(into)] id: String,
    #[prop(into)] name: String,
    #[prop(into)] label: String,
    #[prop(default = InputType::Text)] kind: InputType,
    #[prop(default = None)] value: Option<String>,
    #[prop(default = false)] required: bool,
    #[prop(default = None)] autocomplete: Option<String>,
    #[prop(default = None)] hint: Option<String>,
    #[prop(default = None)] error: Option<String>,
    #[prop(default = false)] disabled: bool,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(
        crate::valid_field_identifier(&id),
        "field id must be a safe HTML identifier"
    );
    debug_assert!(
        crate::valid_field_identifier(&name),
        "field name must be a safe HTML identifier"
    );
    let label_for = id.clone();
    let input_id = id.clone();
    let input_class = if error.is_some() {
        "flora-ui-input flora-ui-input--invalid"
    } else {
        "flora-ui-input"
    };
    let hint_id = hint.as_ref().map(|_| format!("{id}-hint"));
    let error_id = error.as_ref().map(|_| format!("{id}-error"));
    let described_by = [hint_id.clone(), error_id.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let described_by = (!described_by.is_empty()).then_some(described_by);
    let aria_invalid = error.is_some().then_some("true");
    let data_id = node_id.map(NodeId::dom_attr);
    let hint_view = hint.zip(hint_id).map(|(text, hint_id)| {
        view! { <p class="flora-ui-field__hint" id=hint_id>{text}</p> }
    });
    let error_view = error.zip(error_id).map(|(text, error_id)| {
        view! { <p class="flora-ui-field__error" id=error_id role="alert">{text}</p> }
    });
    view! {
        <div class="flora-ui-field" data-flora-id=data_id>
            <label class="flora-ui-field__label" for=label_for>{label}</label>
            <input
                class=input_class
                id=input_id
                name=name
                type=kind.as_str()
                value=value
                required=required
                disabled=disabled
                autocomplete=autocomplete
                aria-invalid=aria_invalid
                aria-describedby=described_by
            />
            {hint_view}
            {error_view}
        </div>
    }
}

/// Form wrapper; the shell owns submission and CSRF handling.
#[component]
pub fn Form(
    #[prop(into)] action: String,
    #[prop(default = FormMethod::Get)] method: FormMethod,
    #[prop(default = None)] aria_label: Option<String>,
    #[prop(default = None)] node_id: Option<NodeId>,
    children: Children,
) -> impl IntoView {
    let data_id = node_id.map(NodeId::dom_attr);
    let children = children();
    view! {
        <form
            class="flora-ui-form"
            action=action
            method=method.as_str()
            aria-label=aria_label
            data-flora-id=data_id
        >{children}</form>
    }
}

/// Hidden input for CSRF/form tokens.
#[component]
pub fn HiddenInput(#[prop(into)] name: String, #[prop(into)] value: String) -> impl IntoView {
    view! { <input type="hidden" name=name value=value/> }
}

#[cfg(all(test, feature = "leptos-ssr"))]
mod tests {
    use super::*;

    fn render(view: impl IntoView) -> String {
        view.into_view().to_html()
    }

    #[test]
    fn button_renders_variant_and_label() {
        let node_id = NodeId::from_domain_key("button", "save", 0);
        let html = render(view! { <Button label="Save" node_id=Some(node_id)/> });
        assert!(html.contains("class=\"flora-ui-button flora-ui-button--primary\""));
        assert!(html.contains("data-flora-id=\""));
        assert!(html.contains(">Save</button>"));
    }

    #[test]
    fn text_renders_heading_and_tone() {
        let html = render(view! {
            <Text content="Title" heading=Some(Heading::H1) tone=TextTone::Secondary/>
        });
        assert!(html.contains("<h1"));
        assert!(html.contains("flora-ui-text--secondary"));
        assert!(html.contains(">Title</h1>"));
    }

    #[test]
    fn card_and_stack_compose_children() {
        let html = render(view! {
            <Card>
                <Stack direction=StackDirection::Horizontal gap=StackGap::Grid>
                    <Text content="Folders"/>
                </Stack>
            </Card>
        });
        assert!(html.contains("class=\"flora-ui-card\""));
        assert!(html.contains("flora-ui-stack--horizontal"));
        assert!(html.contains("flora-ui-stack--gap-grid"));
        assert!(html.contains(">Folders</p>"));
    }

    #[test]
    fn link_renders_variant_current_and_id() {
        let node_id = NodeId::from_domain_key("nav", "rules", 0);
        let html = render(view! {
            <Link href="/rules" label="Rules" variant=LinkVariant::Nav current=true node_id=Some(node_id)/>
        });
        assert!(html.contains("class=\"flora-ui-link flora-ui-link--nav\""));
        assert!(html.contains("href=\"/rules\""));
        assert!(html.contains("aria-current=\"page\""));
        assert!(html.contains("data-flora-id=\""));
    }

    #[test]
    fn list_renders_ordered_plain_and_label() {
        let html = render(view! {
            <List kind=ListKind::Ordered plain=true aria_label=Some("Rules".to_string())>
                <ListItem><Text content="one"/></ListItem>
            </List>
        });
        assert!(html.contains("<ol"));
        assert!(html.contains("class=\"flora-ui-list flora-ui-list--plain\""));
        assert!(html.contains("aria-label=\"Rules\""));
        assert!(html.contains("class=\"flora-ui-list-item\""));
    }

    #[test]
    fn field_renders_the_label_input_and_error_contract() {
        let html = render(view! {
            <Field
                id="settings-email"
                name="email"
                label="Email"
                kind=InputType::Email
                required=true
                autocomplete=Some("email".to_string())
                hint=Some("We never share it.".to_string())
                error=Some("Enter a valid email.".to_string())
            />
        });
        assert!(html.contains("class=\"flora-ui-field\""));
        assert!(html.contains("<label"));
        assert!(html.contains("for=\"settings-email\""));
        assert!(html.contains("id=\"settings-email\""));
        assert!(html.contains("name=\"email\""));
        assert!(html.contains("type=\"email\""));
        assert!(html.contains("autocomplete=\"email\""));
        assert!(
            html.contains("aria-describedby=\"settings-email-hint settings-email-error\""),
            "{html}"
        );
        assert!(html.contains("aria-invalid=\"true\""));
        assert!(html.contains("id=\"settings-email-hint\""));
        assert!(html.contains("id=\"settings-email-error\""));
        assert!(html.contains("role=\"alert\""));
        assert!(html.contains("flora-ui-input--invalid"));
        assert!(html.contains("required"));
    }

    #[test]
    fn form_renders_method_action_and_children() {
        let html = render(view! {
            <Form action="/settings" method=FormMethod::Post aria_label=Some("Settings".to_string())>
                <HiddenInput name="csrf_token" value="token-value"/>
                <Field id="display_name" name="display_name" label="Display name"/>
                <Button label="Save" button_type=ButtonType::Submit/>
            </Form>
        });
        assert!(html.contains("<form"));
        assert!(html.contains("class=\"flora-ui-form\""));
        assert!(html.contains("action=\"/settings\""));
        assert!(html.contains("method=\"post\""));
        assert!(html.contains("aria-label=\"Settings\""));
        assert!(html.contains("type=\"hidden\""));
        assert!(html.contains("name=\"csrf_token\""));
        assert!(html.contains("value=\"token-value\""));
        assert!(html.contains("id=\"display_name\""));
        assert!(html.contains("type=\"submit\""));
    }
}
