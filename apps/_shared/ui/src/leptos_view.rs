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
    AlertTone, AvatarSize, BadgeTone, BreadcrumbItem, ButtonType, ButtonVariant, ChipTone,
    DividerOrientation, FormMethod, Heading, InputType, LinkVariant, ListKind, MenuItem,
    PaginationLink, RadioOption, SelectOption, SkeletonShape, SpinnerSize, StackDirection,
    StackGap, TabItem, TableColumn, TableRow, TextTone, ToastTone,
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
    #[prop(default = None)] aria_live: Option<String>,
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
    // A blank politeness token carries no meaning, so it is skipped like an
    // absent value; the spec renderer applies the same gate and trim.
    let aria_live = aria_live.and_then(|value| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    });
    let children = children();
    match kind {
        ListKind::Unordered => view! {
            <ul class=class aria-label=aria_label aria-live=aria_live data-flora-id=data_id>{children}</ul>
        }
        .into_any(),
        ListKind::Ordered => view! {
            <ol class=class aria-label=aria_label aria-live=aria_live data-flora-id=data_id>{children}</ol>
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

/// Multiline text field: label, textarea, optional hint and error.
#[component]
#[allow(clippy::too_many_arguments)]
pub fn Textarea(
    #[prop(into)] id: String,
    #[prop(into)] name: String,
    #[prop(into)] label: String,
    #[prop(default = None)] value: Option<String>,
    #[prop(default = None)] placeholder: Option<String>,
    #[prop(default = 4)] rows: u32,
    #[prop(default = None)] max_length: Option<u32>,
    #[prop(default = false)] required: bool,
    #[prop(default = None)] autocomplete: Option<String>,
    #[prop(default = None)] hint: Option<String>,
    #[prop(default = None)] error: Option<String>,
    #[prop(default = false)] disabled: bool,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(
        crate::valid_field_identifier(&id),
        "textarea id must be a safe HTML identifier"
    );
    debug_assert!(
        crate::valid_field_identifier(&name),
        "textarea name must be a safe HTML identifier"
    );
    let label_for = id.clone();
    let control_id = id.clone();
    let control_class = if error.is_some() {
        "flora-ui-input flora-ui-textarea flora-ui-input--invalid"
    } else {
        "flora-ui-input flora-ui-textarea"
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
    let rows = rows.to_string();
    let max_length = max_length.map(|limit| limit.to_string());
    let data_id = node_id.map(NodeId::dom_attr);
    let value = value.unwrap_or_default();
    let hint_view = hint.zip(hint_id).map(|(text, hint_id)| {
        view! { <p class="flora-ui-field__hint" id=hint_id>{text}</p> }
    });
    let error_view = error.zip(error_id).map(|(text, error_id)| {
        view! { <p class="flora-ui-field__error" id=error_id role="alert">{text}</p> }
    });
    view! {
        <div class="flora-ui-field" data-flora-id=data_id>
            <label class="flora-ui-field__label" for=label_for>{label}</label>
            <textarea
                class=control_class
                id=control_id
                name=name
                rows=rows
                required=required
                disabled=disabled
                autocomplete=autocomplete
                placeholder=placeholder
                maxlength=max_length
                aria-invalid=aria_invalid
                aria-describedby=described_by
            >{value}</textarea>
            {hint_view}
            {error_view}
        </div>
    }
}

/// Select field: label, select with native options, optional hint and error.
#[component]
#[allow(clippy::too_many_arguments)]
pub fn Select(
    #[prop(into)] id: String,
    #[prop(into)] name: String,
    #[prop(into)] label: String,
    #[prop(default = Vec::new())] options: Vec<SelectOption>,
    #[prop(default = false)] required: bool,
    #[prop(default = false)] disabled: bool,
    #[prop(default = None)] hint: Option<String>,
    #[prop(default = None)] error: Option<String>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(
        crate::valid_field_identifier(&id),
        "select id must be a safe HTML identifier"
    );
    debug_assert!(
        crate::valid_field_identifier(&name),
        "select name must be a safe HTML identifier"
    );
    let label_for = id.clone();
    let control_id = id.clone();
    let control_class = if error.is_some() {
        "flora-ui-input flora-ui-select flora-ui-input--invalid"
    } else {
        "flora-ui-input flora-ui-select"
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
    let option_views = options
        .into_iter()
        .map(|option| {
            view! {
                <option value=option.value selected=option.selected disabled=option.disabled>
                    {option.label}
                </option>
            }
        })
        .collect_view();
    view! {
        <div class="flora-ui-field" data-flora-id=data_id>
            <label class="flora-ui-field__label" for=label_for>{label}</label>
            <select
                class=control_class
                id=control_id
                name=name
                required=required
                disabled=disabled
                aria-invalid=aria_invalid
                aria-describedby=described_by
            >{option_views}</select>
            {hint_view}
            {error_view}
        </div>
    }
}

/// Checkbox field: one checkbox input plus its label in a row.
#[component]
#[allow(clippy::too_many_arguments)]
pub fn Checkbox(
    #[prop(into)] id: String,
    #[prop(into)] name: String,
    #[prop(into)] label: String,
    #[prop(default = None)] value: Option<String>,
    #[prop(default = false)] checked: bool,
    #[prop(default = false)] required: bool,
    #[prop(default = false)] disabled: bool,
    #[prop(default = None)] hint: Option<String>,
    #[prop(default = None)] error: Option<String>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(
        crate::valid_field_identifier(&id),
        "checkbox id must be a safe HTML identifier"
    );
    debug_assert!(
        crate::valid_field_identifier(&name),
        "checkbox name must be a safe HTML identifier"
    );
    let label_for = id.clone();
    let input_id = id.clone();
    let input_class = if error.is_some() {
        "flora-ui-checkbox flora-ui-checkbox--invalid"
    } else {
        "flora-ui-checkbox"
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
            <div class="flora-ui-checkbox-row">
                <input
                    class=input_class
                    type="checkbox"
                    id=input_id
                    name=name
                    value=value
                    checked=checked
                    required=required
                    disabled=disabled
                    aria-invalid=aria_invalid
                    aria-describedby=described_by
                />
                <label class="flora-ui-field__label" for=label_for>{label}</label>
            </div>
            {hint_view}
            {error_view}
        </div>
    }
}

/// Toggle switch: a native checkbox with `role="switch"` and a decorative track.
#[component]
pub fn Switch(
    #[prop(into)] label: String,
    #[prop(into)] name: String,
    #[prop(default = false)] checked: bool,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "switch label is required");
    debug_assert!(
        crate::valid_field_identifier(&name),
        "switch name must be a safe HTML identifier"
    );
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    view! {
        <label class="flora-ui-switch" data-flora-id=data_id>
            <input
                class="flora-ui-switch__input"
                type="checkbox"
                role="switch"
                name=name
                checked=checked
            />
            <span class="flora-ui-switch__track" aria-hidden="true"></span>
            <span class="flora-ui-switch__label">{label}</span>
        </label>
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

/// Text badge or an unlabeled status dot.
#[component]
pub fn Badge(
    #[prop(into)] label: String,
    #[prop(default = BadgeTone::Neutral)] tone: BadgeTone,
    #[prop(default = false)] dot: bool,
    #[prop(default = None)] aria_label: Option<String>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(
        !dot || label.trim().is_empty(),
        "dot badge must not carry text"
    );
    debug_assert!(
        dot || !label.trim().is_empty(),
        "text badge requires a label"
    );
    debug_assert!(
        !dot || aria_label
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        "dot badge requires an aria-label"
    );
    let mut class = format!("flora-ui-badge flora-ui-badge--{}", tone.modifier());
    if dot {
        class.push_str(" flora-ui-badge--dot");
    }
    let data_id = node_id.map(NodeId::dom_attr);
    let text = (!dot).then_some(label);
    view! { <span class=class aria-label=aria_label data-flora-id=data_id>{text}</span> }
}

/// Circular avatar with an image or an initials fallback.
#[component]
pub fn Avatar(
    #[prop(into)] display_name: String,
    #[prop(default = None)] image_url: Option<String>,
    #[prop(default = None)] initials: Option<String>,
    #[prop(default = AvatarSize::Medium)] size: AvatarSize,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(
        !display_name.trim().is_empty(),
        "avatar display name is required"
    );
    let class = format!("flora-ui-avatar flora-ui-avatar--{}", size.modifier());
    let data_id = node_id.map(NodeId::dom_attr);
    let image_src = image_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let initials = initials.unwrap_or_default();
    let art = match image_src {
        Some(src) => view! { <img class="flora-ui-avatar__image" src=src alt=""/> }.into_any(),
        None => {
            debug_assert!(
                !initials.trim().is_empty(),
                "avatar initials are required when the image is absent"
            );
            let initials = initials.trim().to_string();
            view! {
                <span class="flora-ui-avatar__initials" aria-hidden="true">{initials}</span>
            }
            .into_any()
        }
    };
    view! {
        <span class=class role="img" aria-label=display_name data-flora-id=data_id>{art}</span>
    }
}

/// Decorative loading placeholder.
#[component]
pub fn Skeleton(
    #[prop(default = SkeletonShape::Line)] shape: SkeletonShape,
    #[prop(into, default = String::new())] class: String,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    let mut classes = format!("flora-ui-skeleton flora-ui-skeleton--{}", shape.modifier());
    if !class.is_empty() {
        classes.push(' ');
        classes.push_str(&class);
    }
    let data_id = node_id.map(NodeId::dom_attr);
    view! { <span class=classes aria-hidden="true" data-flora-id=data_id></span> }
}

/// Horizontal or vertical separator line.
#[component]
pub fn Divider(
    #[prop(default = DividerOrientation::Horizontal)] orientation: DividerOrientation,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    let class = format!(
        "flora-ui-divider flora-ui-divider--{}",
        orientation.modifier()
    );
    let data_id = node_id.map(NodeId::dom_attr);
    match orientation {
        DividerOrientation::Horizontal => view! {
            <div
                class=class
                role="separator"
                aria-orientation="horizontal"
                data-flora-id=data_id
            ></div>
        }
        .into_any(),
        DividerOrientation::Vertical => view! {
            <div
                class=class
                role="separator"
                aria-orientation="vertical"
                data-flora-id=data_id
            ></div>
        }
        .into_any(),
    }
}

/// Loading spinner with a required accessible label.
#[component]
pub fn Spinner(
    #[prop(into)] label: String,
    #[prop(default = SpinnerSize::Medium)] size: SpinnerSize,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "spinner label is required");
    let class = format!("flora-ui-spinner flora-ui-spinner--{}", size.modifier());
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    view! {
        <span class=class role="status" aria-label=label data-flora-id=data_id>
            <span class="flora-ui-spinner__ring" aria-hidden="true"></span>
        </span>
    }
}

/// Empty state: title and an optional description paragraph.
#[component]
pub fn EmptyState(
    #[prop(into)] title: String,
    #[prop(into, default = None)] description: Option<String>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!title.trim().is_empty(), "empty state title is required");
    let data_id = node_id.map(NodeId::dom_attr);
    let title = title.trim().to_string();
    let description = description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let description_view = description.map(|text| {
        view! { <p class="flora-ui-empty-state__description">{text}</p> }
    });
    view! {
        <section class="flora-ui-empty-state" data-flora-id=data_id>
            <h2 class="flora-ui-empty-state__title">{title}</h2>
            {description_view}
        </section>
    }
}

/// Short label chip.
#[component]
pub fn Chip(
    #[prop(into)] label: String,
    #[prop(default = ChipTone::Neutral)] tone: ChipTone,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "chip label is required");
    let class = format!("flora-ui-chip flora-ui-chip--{}", tone.modifier());
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    view! { <span class=class data-flora-id=data_id>{label}</span> }
}

/// Alert banner with a tone-dependent live role.
#[component]
pub fn Alert(
    #[prop(into)] message: String,
    #[prop(default = AlertTone::Info)] tone: AlertTone,
    #[prop(into, default = None)] title: Option<String>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!message.trim().is_empty(), "alert message is required");
    let class = format!("flora-ui-alert flora-ui-alert--{}", tone.modifier());
    let data_id = node_id.map(NodeId::dom_attr);
    let message = message.trim().to_string();
    let title_view = title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|text| view! { <p class="flora-ui-alert__title">{text}</p> });
    let message_view = view! { <p class="flora-ui-alert__message">{message}</p> };
    match tone {
        AlertTone::Info | AlertTone::Success => view! {
            <div class=class role="status" data-flora-id=data_id>
                {title_view}
                {message_view}
            </div>
        }
        .into_any(),
        AlertTone::Warning | AlertTone::Error => view! {
            <div class=class role="alert" data-flora-id=data_id>
                {title_view}
                {message_view}
            </div>
        }
        .into_any(),
    }
}

/// Toast surface with a tone-dependent live role; the behaviour layer owns
/// dismissal and timers.
#[component]
pub fn Toast(
    #[prop(into)] message: String,
    #[prop(default = ToastTone::Info)] tone: ToastTone,
    #[prop(into, default = None)] title: Option<String>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!message.trim().is_empty(), "toast message is required");
    debug_assert!(
        title
            .as_deref()
            .is_none_or(|title| !title.trim().is_empty()),
        "toast title must not be blank"
    );
    let class = format!("flora-ui-toast flora-ui-toast--{}", tone.modifier());
    let data_id = node_id.map(NodeId::dom_attr);
    let message = message.trim().to_string();
    let title_view = title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|text| view! { <p class="flora-ui-toast__title">{text}</p> });
    let message_view = view! { <p class="flora-ui-toast__message">{message}</p> };
    match tone {
        ToastTone::Info | ToastTone::Success => view! {
            <div class=class role="status" data-flora-id=data_id>
                {title_view}
                {message_view}
            </div>
        }
        .into_any(),
        ToastTone::Warning | ToastTone::Error => view! {
            <div class=class role="alert" data-flora-id=data_id>
                {title_view}
                {message_view}
            </div>
        }
        .into_any(),
    }
}

/// Pagination nav with optional previous and next links.
#[component]
pub fn Pagination(
    #[prop(into)] label: String,
    #[prop(default = None)] previous: Option<PaginationLink>,
    #[prop(default = None)] next: Option<PaginationLink>,
    #[prop(default = None)] status: Option<String>,
    #[prop(into, default = String::new())] class: String,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "pagination label is required");
    debug_assert!(
        previous.is_some() || next.is_some(),
        "pagination requires at least one link"
    );
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    let mut nav_class = String::from("flora-ui-pagination");
    if !class.is_empty() {
        nav_class.push(' ');
        nav_class.push_str(&class);
    }
    let link_view = |link: PaginationLink, rel: &'static str| {
        let href = link.href.trim().to_string();
        let label = link.label.trim().to_string();
        debug_assert!(!href.is_empty(), "pagination link href is required");
        debug_assert!(!label.is_empty(), "pagination link label is required");
        let data_id = link.node_id.map(NodeId::dom_attr);
        view! {
            <a class="flora-ui-pagination__link" rel=rel href=href data-flora-id=data_id>{label}</a>
        }
    };
    let previous_view = previous.map(|link| link_view(link, "prev"));
    let next_view = next.map(|link| link_view(link, "next"));
    // A blank status text carries no meaning, so it is skipped like an absent
    // value; the spec renderer applies the same gate and trim.
    let status_view = status.and_then(|value| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    });
    let status_view = status_view.map(|status| {
        view! { <span class="flora-ui-pagination__status">{status}</span> }
    });
    view! {
        <nav class=nav_class aria-label=label data-flora-id=data_id>
            {previous_view}
            {status_view}
            {next_view}
        </nav>
    }
}

/// Stat: one value above its label.
#[component]
pub fn Stat(
    #[prop(into)] value: String,
    #[prop(into)] label: String,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!value.trim().is_empty(), "stat value is required");
    debug_assert!(!label.trim().is_empty(), "stat label is required");
    let value = value.trim().to_string();
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    view! {
        <div class="flora-ui-stat" data-flora-id=data_id>
            <span class="flora-ui-stat__value">{value}</span>
            <span class="flora-ui-stat__label">{label}</span>
        </div>
    }
}

/// Table with a caption, column headers and body rows.
#[component]
pub fn Table(
    #[prop(into)] caption: String,
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!caption.trim().is_empty(), "table caption is required");
    debug_assert!(!columns.is_empty(), "table columns are required");
    debug_assert!(
        columns.iter().all(|column| !column.label.trim().is_empty()),
        "table column label is required"
    );
    debug_assert!(
        rows.iter().all(|row| row.cells.len() == columns.len()),
        "table row cell count must match the columns"
    );
    let caption = caption.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    let head_cells = columns
        .iter()
        .map(|column| {
            let label = column.label.trim().to_string();
            view! {
                <th class="flora-ui-table__head" scope="col">{label}</th>
            }
        })
        .collect_view();
    let body_rows = rows
        .into_iter()
        .map(|row| {
            let cells = row
                .cells
                .into_iter()
                .map(|cell| view! { <td class="flora-ui-table__cell">{cell}</td> })
                .collect_view();
            view! { <tr>{cells}</tr> }
        })
        .collect_view();
    view! {
        <table class="flora-ui-table" data-flora-id=data_id>
            <caption class="flora-ui-table__caption">{caption}</caption>
            <thead><tr>{head_cells}</tr></thead>
            <tbody>{body_rows}</tbody>
        </table>
    }
}

/// Breadcrumbs nav with links and an optional current-page entry.
#[component]
pub fn Breadcrumbs(
    #[prop(into)] label: String,
    items: Vec<BreadcrumbItem>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "breadcrumbs label is required");
    debug_assert!(!items.is_empty(), "breadcrumbs require at least one item");
    let last_index = items.len().saturating_sub(1);
    debug_assert!(
        items
            .iter()
            .enumerate()
            .all(|(index, item)| index == last_index || item.href.is_some()),
        "only the last breadcrumb item may be current"
    );
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    let item_views = items
        .into_iter()
        .map(|item| {
            let item_label = item.label.trim().to_string();
            debug_assert!(!item_label.is_empty(), "breadcrumb item label is required");
            let content = match item.href {
                Some(href) => {
                    let href = href.trim().to_string();
                    view! {
                        <a class="flora-ui-breadcrumbs__link" href=href>{item_label}</a>
                    }
                    .into_any()
                }
                None => view! {
                    <span class="flora-ui-breadcrumbs__current" aria-current="page">
                        {item_label}
                    </span>
                }
                .into_any(),
            };
            view! { <li class="flora-ui-breadcrumbs__item">{content}</li> }
        })
        .collect_view();
    view! {
        <nav class="flora-ui-breadcrumbs" aria-label=label data-flora-id=data_id>
            <ol class="flora-ui-breadcrumbs__list">{item_views}</ol>
        </nav>
    }
}

/// Native progress bar, determinate when `value` is set.
#[component]
pub fn Progress(
    #[prop(into)] label: String,
    #[prop(default = None)] value: Option<u8>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "progress label is required");
    debug_assert!(
        value.is_none_or(|value| value <= 100),
        "progress value must be at most 100"
    );
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    let value_attr = value.map(|value| value.to_string());
    let fallback = value.map(|value| format!("{value}%"));
    match value {
        Some(_) => view! {
            <progress
                class="flora-ui-progress"
                aria-label=label
                value=value_attr
                max="100"
                data-flora-id=data_id
            >{fallback}</progress>
        }
        .into_any(),
        None => view! {
            <progress class="flora-ui-progress" aria-label=label data-flora-id=data_id></progress>
        }
        .into_any(),
    }
}

/// Tab list with `role="tab"` buttons; the behaviour layer owns roving tabindex.
#[component]
pub fn Tabs(
    #[prop(into)] label: String,
    items: Vec<TabItem>,
    active: usize,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "tabs label is required");
    debug_assert!(!items.is_empty(), "tabs require at least one item");
    debug_assert!(
        active < items.len(),
        "tabs active index must be within the items"
    );
    debug_assert!(
        items
            .iter()
            .all(|item| crate::valid_field_identifier(item.id.trim())),
        "tab id must be a safe HTML identifier"
    );
    debug_assert!(
        items.iter().all(|item| !item.label.trim().is_empty()),
        "tab label is required"
    );
    debug_assert!(
        {
            let mut ids: Vec<&str> = items.iter().map(|item| item.id.trim()).collect();
            ids.sort_unstable();
            ids.windows(2).all(|pair| pair[0] != pair[1])
        },
        "tab ids must be unique"
    );
    debug_assert!(
        items
            .iter()
            .filter_map(|item| item.controls.as_deref())
            .all(|controls| {
                let controls = controls.trim();
                !controls.is_empty() && crate::valid_field_identifier(controls)
            }),
        "tab controls must be a safe HTML identifier"
    );
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    let tab_views = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let id = item.id.trim().to_string();
            let tab_label = item.label.trim().to_string();
            let controls = item.controls.map(|value| value.trim().to_string());
            let selected = if index == active { "true" } else { "false" };
            let class = if index == active {
                "flora-ui-tabs__tab flora-ui-tabs__tab--active"
            } else {
                "flora-ui-tabs__tab"
            };
            view! {
                <button
                    class=class
                    type="button"
                    role="tab"
                    id=id
                    aria-selected=selected
                    aria-controls=controls
                >{tab_label}</button>
            }
        })
        .collect_view();
    view! {
        <div class="flora-ui-tabs" data-flora-id=data_id>
            <div class="flora-ui-tabs__list" role="tablist" aria-label=label>{tab_views}</div>
        </div>
    }
}

/// Tooltip span referenced by `aria-describedby`.
#[component]
pub fn Tooltip(
    #[prop(into)] id: String,
    #[prop(into)] text: String,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(
        crate::valid_field_identifier(id.trim()),
        "tooltip id must be a safe HTML identifier"
    );
    debug_assert!(!text.trim().is_empty(), "tooltip text is required");
    let id = id.trim().to_string();
    let text = text.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    view! {
        <span class="flora-ui-tooltip" role="tooltip" id=id data-flora-id=data_id>{text}</span>
    }
}

/// Dialog surface; `modal` is the caller's guarantee that focus is trapped.
#[component]
pub fn Dialog(
    #[prop(into)] label: String,
    #[prop(into)] body: String,
    #[prop(into, default = None)] title: Option<String>,
    #[prop(default = true)] modal: bool,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "dialog label is required");
    debug_assert!(!body.trim().is_empty(), "dialog body is required");
    debug_assert!(
        title
            .as_deref()
            .is_none_or(|title| !title.trim().is_empty()),
        "dialog title must not be blank"
    );
    let label = label.trim().to_string();
    let body = body.trim().to_string();
    let title = title.map(|title| title.trim().to_string());
    let aria_modal = modal.then_some("true");
    let data_id = node_id.map(NodeId::dom_attr);
    let title_view = title.map(|title| {
        view! { <p class="flora-ui-dialog__title">{title}</p> }
    });
    view! {
        <div
            class="flora-ui-dialog"
            role="dialog"
            aria-label=label
            aria-modal=aria_modal
            data-flora-id=data_id
        >
            {title_view}
            <p class="flora-ui-dialog__body">{body}</p>
        </div>
    }
}

/// Menu list; the behaviour layer owns keyboard handling and focus.
#[component]
pub fn Menu(
    #[prop(into)] label: String,
    items: Vec<MenuItem>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "menu label is required");
    debug_assert!(!items.is_empty(), "menu requires at least one item");
    debug_assert!(
        items.iter().all(|item| !item.label.trim().is_empty()),
        "menu item label is required"
    );
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    let item_views = items
        .into_iter()
        .map(|item| {
            let item_label = item.label.trim().to_string();
            let class = if item.danger {
                "flora-ui-menu__item flora-ui-menu__item--danger"
            } else {
                "flora-ui-menu__item"
            };
            view! {
                <button class=class type="button" role="menuitem">{item_label}</button>
            }
        })
        .collect_view();
    view! {
        <div class="flora-ui-menu" role="menu" aria-label=label data-flora-id=data_id>
            {item_views}
        </div>
    }
}

/// Radio group; the behaviour layer owns arrow-key navigation.
#[component]
pub fn RadioGroup(
    #[prop(into)] label: String,
    #[prop(into)] name: String,
    options: Vec<RadioOption>,
    #[prop(default = None)] node_id: Option<NodeId>,
) -> impl IntoView {
    debug_assert!(!label.trim().is_empty(), "radio group label is required");
    debug_assert!(
        crate::valid_field_identifier(&name),
        "radio group name must be a safe HTML identifier"
    );
    debug_assert!(
        !options.is_empty(),
        "radio group requires at least one option"
    );
    debug_assert!(
        options
            .iter()
            .all(|option| crate::valid_field_identifier(option.id.trim())),
        "radio option id must be a safe HTML identifier"
    );
    debug_assert!(
        {
            let mut ids: Vec<&str> = options.iter().map(|option| option.id.trim()).collect();
            ids.sort_unstable();
            ids.windows(2).all(|pair| pair[0] != pair[1])
        },
        "radio option ids must be unique"
    );
    debug_assert!(
        options.iter().all(|option| !option.value.trim().is_empty()),
        "radio option value is required"
    );
    debug_assert!(
        options.iter().all(|option| !option.label.trim().is_empty()),
        "radio option label is required"
    );
    debug_assert!(
        options.iter().filter(|option| option.checked).count() <= 1,
        "at most one radio option may be checked"
    );
    let label = label.trim().to_string();
    let data_id = node_id.map(NodeId::dom_attr);
    let row_views = options
        .into_iter()
        .map(|option| {
            let id = option.id.trim().to_string();
            let label_for = id.clone();
            let input_name = name.clone();
            let value = option.value.trim().to_string();
            let option_label = option.label.trim().to_string();
            view! {
                <div class="flora-ui-radio-row">
                    <input
                        class="flora-ui-radio"
                        type="radio"
                        id=id
                        name=input_name
                        value=value
                        checked=option.checked
                    />
                    <label class="flora-ui-radio__label" for=label_for>{option_label}</label>
                </div>
            }
        })
        .collect_view();
    view! {
        <div
            class="flora-ui-radio-group"
            role="radiogroup"
            aria-label=label
            data-flora-id=data_id
        >{row_views}</div>
    }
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
    fn unordered_list_announces_politeness_only_for_a_non_blank_value() {
        let html = render(view! {
            <List aria_live=Some("polite".to_string())>
                <ListItem><Text content="one"/></ListItem>
            </List>
        });
        assert!(html.contains("<ul"));
        assert!(html.contains("aria-live=\"polite\""), "{html}");

        let html = render(view! {
            <List aria_live=None>
                <ListItem><Text content="one"/></ListItem>
            </List>
        });
        assert!(html.contains("<ul"));
        assert!(!html.contains("aria-live"), "{html}");

        let html = render(view! {
            <List aria_live=Some("   ".to_string())>
                <ListItem><Text content="one"/></ListItem>
            </List>
        });
        assert!(!html.contains("aria-live"), "{html}");
    }

    #[test]
    fn ordered_list_announces_politeness_only_for_a_non_blank_value() {
        let html = render(view! {
            <List kind=ListKind::Ordered aria_live=Some("polite".to_string())>
                <ListItem><Text content="one"/></ListItem>
            </List>
        });
        assert!(html.contains("<ol"));
        assert!(html.contains("aria-live=\"polite\""), "{html}");

        let html = render(view! {
            <List kind=ListKind::Ordered aria_live=None>
                <ListItem><Text content="one"/></ListItem>
            </List>
        });
        assert!(html.contains("<ol"));
        assert!(!html.contains("aria-live"), "{html}");

        let html = render(view! {
            <List kind=ListKind::Ordered aria_live=Some("  assertive  ".to_string())>
                <ListItem><Text content="one"/></ListItem>
            </List>
        });
        assert!(html.contains("aria-live=\"assertive\""), "{html}");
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

    #[test]
    fn textarea_renders_rows_text_and_aria() {
        let html = render(view! {
            <Textarea
                id="settings-bio"
                name="bio"
                label="Bio"
                value=Some("Hello".to_string())
                placeholder=Some("Tell us about yourself".to_string())
                rows=6
                max_length=Some(280)
                required=true
                hint=Some("Up to 280 characters.".to_string())
                error=Some("Bio is too long.".to_string())
            />
        });
        assert!(html.contains("class=\"flora-ui-field\""));
        assert!(html.contains("<textarea"));
        assert!(
            html.contains("class=\"flora-ui-input flora-ui-textarea flora-ui-input--invalid\"")
        );
        assert!(html.contains("for=\"settings-bio\""));
        assert!(html.contains("id=\"settings-bio\""));
        assert!(html.contains("name=\"bio\""));
        assert!(html.contains("rows=\"6\""));
        assert!(html.contains("maxlength=\"280\""));
        assert!(html.contains("placeholder=\"Tell us about yourself\""));
        assert!(html.contains(">Hello</textarea>"));
        assert!(
            html.contains("aria-describedby=\"settings-bio-hint settings-bio-error\""),
            "{html}"
        );
        assert!(html.contains("aria-invalid=\"true\""));
        assert!(html.contains("id=\"settings-bio-hint\""));
        assert!(html.contains("id=\"settings-bio-error\""));
        assert!(html.contains("role=\"alert\""));
    }

    #[test]
    fn select_renders_options_and_selection() {
        let mut ru = SelectOption::new("ru", "Russian");
        ru.selected = true;
        let mut en = SelectOption::new("en", "English");
        en.disabled = true;
        let html = render(view! {
            <Select
                id="settings-locale"
                name="locale"
                label="Locale"
                options=vec![ru, en]
                required=true
                hint=Some("Interface language.".to_string())
            />
        });
        assert!(html.contains("<select"));
        assert!(html.contains("class=\"flora-ui-input flora-ui-select\""));
        assert!(html.contains("for=\"settings-locale\""));
        assert!(html.contains("id=\"settings-locale\""));
        assert!(
            html.contains("><option") || html.contains("<option "),
            "{html}"
        );
        assert!(html.contains("value=\"ru\""));
        assert!(html.contains(">Russian</option>"));
        assert!(html.contains("selected"), "{html}");
        assert!(html.contains("value=\"en\""));
        assert!(html.contains(">English</option>"));
        assert!(html.contains("disabled"), "{html}");
        assert!(
            html.contains("aria-describedby=\"settings-locale-hint\""),
            "{html}"
        );
    }

    #[test]
    fn checkbox_renders_input_row_and_label() {
        let html = render(view! {
            <Checkbox
                id="settings-news"
                name="news"
                label="Newsletter"
                value=Some("yes".to_string())
                checked=true
                required=true
                error=Some("Consent is required.".to_string())
            />
        });
        assert!(html.contains("class=\"flora-ui-checkbox-row\""));
        assert!(html.contains("<input"));
        assert!(html.contains("type=\"checkbox\""));
        assert!(html.contains("class=\"flora-ui-checkbox flora-ui-checkbox--invalid\""));
        assert!(html.contains("id=\"settings-news\""));
        assert!(html.contains("name=\"news\""));
        assert!(html.contains("value=\"yes\""));
        assert!(html.contains("checked"), "{html}");
        assert!(html.contains("for=\"settings-news\""));
        assert!(
            html.contains("aria-describedby=\"settings-news-error\""),
            "{html}"
        );
        assert!(html.contains("aria-invalid=\"true\""));
        assert!(html.contains("id=\"settings-news-error\""));
    }

    #[test]
    fn switch_renders_input_track_and_label() {
        let node_id = NodeId::from_domain_key("switch", "notifications", 0);
        let html = render(view! {
            <Switch label=" Notifications " name="notifications" checked=true node_id=Some(node_id)/>
        });
        assert!(html.contains("class=\"flora-ui-switch\""), "{html}");
        assert!(html.contains("class=\"flora-ui-switch__input\""), "{html}");
        assert!(html.contains("type=\"checkbox\""), "{html}");
        assert!(html.contains("role=\"switch\""), "{html}");
        assert!(html.contains("name=\"notifications\""), "{html}");
        assert!(html.contains("checked"), "{html}");
        assert!(
            html.contains("class=\"flora-ui-switch__track\" aria-hidden=\"true\""),
            "{html}"
        );
        assert!(
            html.contains("<span class=\"flora-ui-switch__label\">Notifications</span>"),
            "{html}"
        );
        assert!(html.contains("data-flora-id=\""), "{html}");
        assert!(!html.contains("tabindex"), "{html}");
        assert!(!html.contains("style=\""), "{html}");

        let html = render(view! { <Switch label="Notifications" name="notifications"/> });
        assert!(!html.contains("checked"), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
    }

    #[test]
    fn badge_renders_label_and_dot_state() {
        let html = render(view! { <Badge label="3" tone=BadgeTone::Accent/> });
        assert!(html.contains("class=\"flora-ui-badge flora-ui-badge--accent\""));
        assert!(html.contains(">3</span>"));

        let html = render(view! {
            <Badge label="" tone=BadgeTone::Signal dot=true aria_label=Some("Online".to_string())/>
        });
        assert!(
            html.contains("class=\"flora-ui-badge flora-ui-badge--signal flora-ui-badge--dot\""),
            "{html}"
        );
        assert!(html.contains("aria-label=\"Online\""));
        assert!(
            !html.contains(">Online<"),
            "dot badge renders no text: {html}"
        );
    }

    #[test]
    fn avatar_renders_image_or_initials() {
        let html = render(view! {
            <Avatar
                display_name="Ada Lovelace"
                image_url=Some("https://cdn.example/ada.png".to_string())
                size=AvatarSize::Large
            />
        });
        assert!(html.contains("class=\"flora-ui-avatar flora-ui-avatar--large\""));
        assert!(html.contains("role=\"img\""));
        assert!(html.contains("aria-label=\"Ada Lovelace\""));
        assert!(html.contains("class=\"flora-ui-avatar__image\""));
        assert!(html.contains("src=\"https://cdn.example/ada.png\""));
        assert!(html.contains("alt=\"\""));

        let html = render(view! { <Avatar display_name="Ada" initials=Some("AL".to_string())/> });
        assert!(html.contains("class=\"flora-ui-avatar flora-ui-avatar--medium\""));
        assert!(html.contains("class=\"flora-ui-avatar__initials\""));
        assert!(html.contains("aria-hidden=\"true\""));
        assert!(html.contains(">AL</span>"));
    }

    #[test]
    fn skeleton_renders_shape_extra_class_and_hidden_state() {
        let html = render(view! {
            <Skeleton shape=SkeletonShape::Circle class="flora-ui-skeleton-test"/>
        });
        assert!(
            html.contains(
                "class=\"flora-ui-skeleton flora-ui-skeleton--circle flora-ui-skeleton-test\""
            ),
            "{html}"
        );
        assert!(html.contains("aria-hidden=\"true\""));

        let html = render(view! { <Skeleton shape=SkeletonShape::Block/> });
        assert!(html.contains("class=\"flora-ui-skeleton flora-ui-skeleton--block\""));
    }

    #[test]
    fn divider_renders_orientation_and_separator_role() {
        let html = render(view! { <Divider/> });
        assert!(html.contains("class=\"flora-ui-divider flora-ui-divider--horizontal\""));
        assert!(html.contains("role=\"separator\""));
        assert!(html.contains("aria-orientation=\"horizontal\""));

        let node_id = NodeId::from_domain_key("divider", "folders", 0);
        let html = render(view! {
            <Divider orientation=DividerOrientation::Vertical node_id=Some(node_id)/>
        });
        assert!(html.contains("class=\"flora-ui-divider flora-ui-divider--vertical\""));
        assert!(html.contains("aria-orientation=\"vertical\""));
        assert!(html.contains("data-flora-id=\""));
    }

    #[test]
    fn spinner_renders_accessible_status_and_ring() {
        let html = render(view! { <Spinner label="Loading" size=SpinnerSize::Large/> });
        assert!(
            html.contains("class=\"flora-ui-spinner flora-ui-spinner--lg\""),
            "{html}"
        );
        assert!(html.contains("role=\"status\""));
        assert!(html.contains("aria-label=\"Loading\""));
        assert!(html.contains("class=\"flora-ui-spinner__ring\""));
        assert!(html.contains("aria-hidden=\"true\""));

        let html = render(view! { <Spinner label="Loading"/> });
        assert!(html.contains("flora-ui-spinner--md"), "{html}");
    }

    #[test]
    fn empty_state_renders_title_and_optional_description() {
        let html = render(view! { <EmptyState title="Nothing here"/> });
        assert!(html.contains("class=\"flora-ui-empty-state\""));
        assert!(
            html.contains("<h2 class=\"flora-ui-empty-state__title\">Nothing here</h2>"),
            "{html}"
        );
        assert!(
            !html.contains("flora-ui-empty-state__description"),
            "{html}"
        );

        let html = render(view! {
            <EmptyState title="Nothing here" description=Some("Try another search.".to_string())/>
        });
        assert!(
            html.contains("class=\"flora-ui-empty-state__description\">Try another search.</p>"),
            "{html}"
        );

        let html = render(view! {
            <EmptyState title="Nothing here" description=Some("   ".to_string())/>
        });
        assert!(
            !html.contains("flora-ui-empty-state__description"),
            "{html}"
        );
    }

    #[test]
    fn chip_renders_tone_and_label() {
        let html = render(view! { <Chip label=" New "/> });
        assert!(html.contains("class=\"flora-ui-chip flora-ui-chip--neutral\""));
        assert!(html.contains(">New</span>"));

        let html = render(view! { <Chip label="Featured" tone=ChipTone::Accent/> });
        assert!(html.contains("class=\"flora-ui-chip flora-ui-chip--accent\""));
        assert!(html.contains(">Featured</span>"));
    }

    #[test]
    fn alert_renders_tone_role_title_and_message() {
        let node_id = NodeId::from_domain_key("alert", "settings", 0);
        let html = render(view! {
            <Alert
                message="  Saved  "
                tone=AlertTone::Success
                title=Some(" Done ".to_string())
                node_id=Some(node_id)
            />
        });
        assert!(
            html.contains("class=\"flora-ui-alert flora-ui-alert--success\""),
            "{html}"
        );
        assert!(html.contains("role=\"status\""), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");
        assert!(
            html.contains("<p class=\"flora-ui-alert__title\">Done</p>"),
            "{html}"
        );
        assert!(
            html.contains("<p class=\"flora-ui-alert__message\">Saved</p>"),
            "{html}"
        );

        let html = render(view! { <Alert message="Failed" tone=AlertTone::Error/> });
        assert!(
            html.contains("class=\"flora-ui-alert flora-ui-alert--error\""),
            "{html}"
        );
        assert!(html.contains("role=\"alert\""), "{html}");
        assert!(!html.contains("flora-ui-alert__title"), "{html}");
    }

    #[test]
    fn toast_renders_tone_role_title_and_message() {
        let node_id = NodeId::from_domain_key("toast", "draft", 0);
        let html = render(view! {
            <Toast
                message="  Draft saved.  "
                tone=ToastTone::Warning
                title=Some(" Heads up ".to_string())
                node_id=Some(node_id)
            />
        });
        assert!(
            html.contains("class=\"flora-ui-toast flora-ui-toast--warning\""),
            "{html}"
        );
        assert!(html.contains("role=\"alert\""), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");
        assert!(
            html.contains("<p class=\"flora-ui-toast__title\">Heads up</p>"),
            "{html}"
        );
        assert!(
            html.contains("<p class=\"flora-ui-toast__message\">Draft saved.</p>"),
            "{html}"
        );

        let html = render(view! { <Toast message="Synced" tone=ToastTone::Info/> });
        assert!(
            html.contains("class=\"flora-ui-toast flora-ui-toast--info\""),
            "{html}"
        );
        assert!(html.contains("role=\"status\""), "{html}");
        assert!(!html.contains("flora-ui-toast__title"), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
    }

    #[test]
    fn pagination_renders_previous_then_next() {
        let previous = PaginationLink::new(" /folders?page=1 ", " Newer ");
        let next = PaginationLink::new("/folders?page=3", " Older ");
        let html = render(view! {
            <Pagination label=" Folder pages " previous=Some(previous) next=Some(next)/>
        });
        assert!(html.contains("<nav"), "{html}");
        assert!(html.contains("class=\"flora-ui-pagination\""), "{html}");
        assert!(html.contains("aria-label=\"Folder pages\""), "{html}");
        assert!(html.contains("rel=\"prev\""), "{html}");
        assert!(html.contains("href=\"/folders?page=1\""), "{html}");
        assert!(html.contains(">Newer</a>"), "{html}");
        assert!(html.contains("rel=\"next\""), "{html}");
        assert!(html.contains("href=\"/folders?page=3\""), "{html}");
        assert!(html.contains(">Older</a>"), "{html}");
        let previous_at = html.find("rel=\"prev\"").expect("prev");
        let next_at = html.find("rel=\"next\"").expect("next");
        assert!(previous_at < next_at, "previous renders first: {html}");

        let html = render(view! {
            <Pagination label="Pages" next=Some(PaginationLink::new("/feed?page=2", "Next"))/>
        });
        assert!(!html.contains("rel=\"prev\""), "{html}");
        assert!(html.contains("rel=\"next\""), "{html}");
    }

    #[test]
    fn pagination_renders_status_class_and_link_ids() {
        let previous_id = NodeId::from_domain_key("pagination", "/feed?page=1", 0);
        let next_id = NodeId::from_domain_key("pagination", "/feed?page=3", 0);
        let previous = PaginationLink::new(" /feed?page=1 ", " Newer ").with_node_id(previous_id);
        let next = PaginationLink::new(" /feed?page=3 ", " Older ").with_node_id(next_id);
        let html = render(view! {
            <Pagination
                label=" Feed pages "
                previous=Some(previous)
                next=Some(next)
                status=Some(" Page 2 of 5 ".to_string())
                class="flora-ui-pagination-test"
            />
        });
        assert!(
            html.contains("class=\"flora-ui-pagination flora-ui-pagination-test\""),
            "{html}"
        );
        assert!(
            html.contains("<span class=\"flora-ui-pagination__status\">Page 2 of 5</span>"),
            "{html}"
        );
        assert!(
            html.contains(&format!("data-flora-id=\"{}\"", previous_id.dom_attr())),
            "{html}"
        );
        assert!(
            html.contains(&format!("data-flora-id=\"{}\"", next_id.dom_attr())),
            "{html}"
        );
        let previous_at = html.find("rel=\"prev\"").expect("prev");
        let status_at = html.find("flora-ui-pagination__status").expect("status");
        let next_at = html.find("rel=\"next\"").expect("next");
        assert!(
            previous_at < status_at && status_at < next_at,
            "previous then status then next: {html}"
        );
    }

    #[test]
    fn pagination_omits_absent_and_blank_status() {
        let previous = PaginationLink::new("/feed?page=1", "Newer");
        let html = render(view! {
            <Pagination label="Feed pages" previous=Some(previous)/>
        });
        assert!(!html.contains("flora-ui-pagination__status"), "{html}");

        let next = PaginationLink::new("/feed?page=2", "Older");
        let html = render(view! {
            <Pagination label="Feed pages" next=Some(next) status=Some("   ".to_string())/>
        });
        assert!(!html.contains("flora-ui-pagination__status"), "{html}");
        assert!(html.contains("class=\"flora-ui-pagination\""), "{html}");
    }

    #[test]
    fn pagination_links_without_node_id_stay_unhydrated() {
        let next = PaginationLink::new("/feed?page=2", "Older");
        assert!(next.node_id.is_none());
        let html = render(view! {
            <Pagination label="Feed pages" next=Some(next)/>
        });
        assert!(!html.contains("data-flora-id"), "{html}");
    }

    #[test]
    fn stat_renders_value_and_label() {
        let html = render(view! { <Stat value=" 1 284 " label=" Members "/> });
        assert!(html.contains("class=\"flora-ui-stat\""), "{html}");
        assert!(
            html.contains("<span class=\"flora-ui-stat__value\">1 284</span>"),
            "{html}"
        );
        assert!(
            html.contains("<span class=\"flora-ui-stat__label\">Members</span>"),
            "{html}"
        );
    }

    #[test]
    fn table_renders_caption_head_scope_and_body_cells() {
        let node_id = NodeId::from_domain_key("table", "members", 0);
        let html = render(view! {
            <Table
                caption=" Members "
                columns=vec![
                    TableColumn::new(" Name "),
                    TableColumn::new("Role"),
                ]
                rows=vec![
                    TableRow::new(vec!["Ada".to_string(), "Admin".to_string()]),
                    TableRow::new(vec!["Bob".to_string(), "Member".to_string()]),
                ]
                node_id=Some(node_id)
            />
        });
        assert!(html.contains("<table"), "{html}");
        assert!(html.contains("class=\"flora-ui-table\""), "{html}");
        assert!(
            html.contains("<caption class=\"flora-ui-table__caption\">Members</caption>"),
            "{html}"
        );
        assert!(html.contains("class=\"flora-ui-table__head\""), "{html}");
        assert!(html.contains("scope=\"col\""), "{html}");
        assert!(html.contains(">Name</th>"), "{html}");
        assert!(html.contains(">Role</th>"), "{html}");
        assert!(
            html.contains("<td class=\"flora-ui-table__cell\">Ada</td>"),
            "{html}"
        );
        assert!(html.contains(">Admin</td>"), "{html}");
        assert!(
            html.contains("<td class=\"flora-ui-table__cell\">Bob</td>"),
            "{html}"
        );
        assert!(html.contains(">Member</td>"), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");
        let head_at = html.find("<thead>").expect("thead");
        let body_at = html.find("<tbody>").expect("tbody");
        assert!(head_at < body_at, "thead precedes tbody: {html}");
        let ada_at = html.find(">Ada</td>").expect("Ada");
        let bob_at = html.find(">Bob</td>").expect("Bob");
        assert!(ada_at < bob_at, "rows keep their order: {html}");
    }

    #[test]
    fn breadcrumbs_render_links_and_current_page() {
        let node_id = NodeId::from_domain_key("breadcrumbs", "docs", 0);
        let html = render(view! {
            <Breadcrumbs
                label=" Docs path "
                items=vec![
                    BreadcrumbItem::link(" /docs ", " Docs "),
                    BreadcrumbItem::current(" Breadcrumbs "),
                ]
                node_id=Some(node_id)
            />
        });
        assert!(html.contains("<nav"), "{html}");
        assert!(html.contains("class=\"flora-ui-breadcrumbs\""), "{html}");
        assert!(html.contains("aria-label=\"Docs path\""), "{html}");
        assert!(
            html.contains("class=\"flora-ui-breadcrumbs__list\""),
            "{html}"
        );
        assert!(
            html.contains("class=\"flora-ui-breadcrumbs__item\""),
            "{html}"
        );
        assert!(html.contains("href=\"/docs\""), "{html}");
        assert!(html.contains(">Docs</a>"), "{html}");
        assert!(html.contains("aria-current=\"page\""), "{html}");
        assert!(
            html.contains("class=\"flora-ui-breadcrumbs__current\""),
            "{html}"
        );
        assert!(html.contains(">Breadcrumbs</span>"), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");

        let html = render(view! {
            <Breadcrumbs
                label="Path"
                items=vec![
                    BreadcrumbItem::link("/a", "A"),
                    BreadcrumbItem::link("/b", "B"),
                ]
            />
        });
        assert!(!html.contains("aria-current"), "{html}");
        assert!(html.contains("href=\"/b\""), "{html}");
        assert!(html.contains(">B</a>"), "{html}");
    }

    #[test]
    fn progress_renders_determinate_and_indeterminate_states() {
        let node_id = NodeId::from_domain_key("progress", "upload", 0);
        let html = render(view! {
            <Progress label=" Upload progress " value=Some(42) node_id=Some(node_id)/>
        });
        assert!(html.contains("class=\"flora-ui-progress\""), "{html}");
        assert!(html.contains("aria-label=\"Upload progress\""), "{html}");
        assert!(html.contains("value=\"42\""), "{html}");
        assert!(html.contains("max=\"100\""), "{html}");
        assert!(html.contains(">42%</progress>"), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");

        let html = render(view! { <Progress label=" Upload progress "/> });
        assert!(html.contains("class=\"flora-ui-progress\""), "{html}");
        assert!(html.contains("aria-label=\"Upload progress\""), "{html}");
        assert!(!html.contains("value=\""), "{html}");
        assert!(!html.contains("max=\""), "{html}");
        assert!(!html.contains("%</progress>"), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
    }

    #[test]
    fn tabs_render_tablist_tabs_and_selected_state() {
        let node_id = NodeId::from_domain_key("tabs", "inbox", 0);
        let html = render(view! {
            <Tabs
                label=" Inbox tabs "
                items=vec![
                    TabItem::new(" tab-unread ", " Unread "),
                    TabItem::new("tab-all", "All").with_controls("panel-all"),
                ]
                active=0
                node_id=Some(node_id)
            />
        });
        assert!(html.contains("class=\"flora-ui-tabs\""), "{html}");
        assert!(html.contains("class=\"flora-ui-tabs__list\""), "{html}");
        assert!(html.contains("role=\"tablist\""), "{html}");
        assert!(html.contains("aria-label=\"Inbox tabs\""), "{html}");
        assert!(html.contains("role=\"tab\""), "{html}");
        assert!(html.contains("id=\"tab-unread\""), "{html}");
        assert!(html.contains("aria-selected=\"true\""), "{html}");
        assert!(html.contains("aria-selected=\"false\""), "{html}");
        assert!(
            html.contains("class=\"flora-ui-tabs__tab flora-ui-tabs__tab--active\""),
            "{html}"
        );
        assert!(html.contains("aria-controls=\"panel-all\""), "{html}");
        assert!(html.contains(">Unread</button>"), "{html}");
        assert!(html.contains(">All</button>"), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");

        let html = render(view! {
            <Tabs label="Inbox tabs" items=vec![TabItem::new("tab-unread", "Unread")] active=0/>
        });
        assert!(!html.contains("aria-controls"), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
        assert!(!html.contains("tabindex"), "{html}");
    }

    #[test]
    fn tooltip_renders_role_id_and_trimmed_text() {
        let node_id = NodeId::from_domain_key("tooltip", "save", 0);
        let html = render(view! {
            <Tooltip id=" tooltip-save " text=" Saves the draft " node_id=Some(node_id)/>
        });
        assert!(html.contains("class=\"flora-ui-tooltip\""), "{html}");
        assert!(html.contains("role=\"tooltip\""), "{html}");
        assert!(html.contains("id=\"tooltip-save\""), "{html}");
        assert!(html.contains(">Saves the draft</span>"), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");

        let html = render(view! { <Tooltip id="tooltip-save" text="Saves"/> });
        assert!(html.contains(">Saves</span>"), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
    }

    #[test]
    fn dialog_renders_role_label_title_body_and_modal_state() {
        let node_id = NodeId::from_domain_key("dialog", "delete", 0);
        let html = render(view! {
            <Dialog
                label=" Confirm deletion "
                body=" This cannot be undone. "
                title=Some(" Delete account ".to_string())
                node_id=Some(node_id)
            />
        });
        assert!(html.contains("class=\"flora-ui-dialog\""), "{html}");
        assert!(html.contains("role=\"dialog\""), "{html}");
        assert!(html.contains("aria-label=\"Confirm deletion\""), "{html}");
        assert!(html.contains("aria-modal=\"true\""), "{html}");
        assert!(html.contains("class=\"flora-ui-dialog__title\""), "{html}");
        assert!(html.contains(">Delete account</p>"), "{html}");
        assert!(html.contains("class=\"flora-ui-dialog__body\""), "{html}");
        assert!(html.contains(">This cannot be undone.</p>"), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");

        let html = render(view! {
            <Dialog label="Settings" body="Section body" modal=false/>
        });
        assert!(html.contains("aria-label=\"Settings\""), "{html}");
        assert!(!html.contains("aria-modal"), "{html}");
        assert!(!html.contains("flora-ui-dialog__title"), "{html}");
        assert!(html.contains(">Section body</p>"), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
    }

    #[test]
    fn menu_renders_roles_and_danger_item() {
        let node_id = NodeId::from_domain_key("menu", "account", 0);
        let html = render(view! {
            <Menu
                label=" Account actions "
                items=vec![
                    MenuItem::new(" Open profile "),
                    MenuItem::new(" Delete account ").danger(),
                ]
                node_id=Some(node_id)
            />
        });
        assert!(html.contains("class=\"flora-ui-menu\""), "{html}");
        assert!(html.contains("role=\"menu\""), "{html}");
        assert!(html.contains("aria-label=\"Account actions\""), "{html}");
        assert!(html.contains("type=\"button\""), "{html}");
        assert!(html.contains("role=\"menuitem\""), "{html}");
        assert!(html.contains(">Open profile</button>"), "{html}");
        assert!(
            html.contains("class=\"flora-ui-menu__item flora-ui-menu__item--danger\""),
            "{html}"
        );
        assert!(html.contains(">Delete account</button>"), "{html}");
        assert!(!html.contains("tabindex"), "{html}");
        assert!(html.contains("data-flora-id=\""), "{html}");

        let html = render(view! {
            <Menu label="Actions" items=vec![MenuItem::new("Open")]/>
        });
        assert!(!html.contains("flora-ui-menu__item--danger"), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
    }

    #[test]
    fn radio_group_renders_options_and_single_checked_state() {
        let mut express = RadioOption::new(" delivery-express ", " express ", " Express ");
        express.checked = true;
        let html = render(view! {
            <RadioGroup
                label=" Delivery speed "
                name="delivery"
                options=vec![
                    RadioOption::new(" delivery-standard ", " standard ", " Standard "),
                    express,
                ]
            />
        });
        assert!(html.contains("class=\"flora-ui-radio-group\""), "{html}");
        assert!(html.contains("role=\"radiogroup\""), "{html}");
        assert!(html.contains("aria-label=\"Delivery speed\""), "{html}");
        assert_eq!(html.matches("class=\"flora-ui-radio-row\"").count(), 2);
        assert!(html.contains("class=\"flora-ui-radio\""), "{html}");
        assert!(html.contains("type=\"radio\""), "{html}");
        assert!(html.contains("id=\"delivery-standard\""), "{html}");
        assert!(html.contains("id=\"delivery-express\""), "{html}");
        assert_eq!(html.matches("name=\"delivery\"").count(), 2);
        assert!(html.contains("value=\"standard\""), "{html}");
        assert!(html.contains("value=\"express\""), "{html}");
        assert!(html.contains("class=\"flora-ui-radio__label\""), "{html}");
        assert!(html.contains("for=\"delivery-standard\""), "{html}");
        assert!(html.contains("for=\"delivery-express\""), "{html}");
        assert!(html.contains(">Standard</label>"), "{html}");
        assert!(html.contains(">Express</label>"), "{html}");
        assert_eq!(html.matches("checked").count(), 1, "{html}");
        assert!(!html.contains("checked=\"false\""), "{html}");
        assert!(!html.contains("data-flora-id"), "{html}");
    }
}
