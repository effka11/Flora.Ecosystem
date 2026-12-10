#![forbid(unsafe_code)]
//! W6b component artifacts: a byte-exact HTML golden snapshot of every public
//! component builder and an accessibility contract matrix checked by walking
//! the `Element` tree (no document parsing).
//!
//! The golden lives in `tests/snapshots/component_html.txt`. Regenerate it with
//! `FLORA_UI_UPDATE_SNAPSHOTS=1 cargo test -p flora-ui --test component_artifacts`
//! and review the diff before committing.
//!
//! The checked-in file is LF. Checkouts with `core.autocrlf=true` rewrite text
//! files to CRLF, so the reader folds CRLF back to LF before the comparison;
//! nothing else is normalized.

use std::fs;
use std::path::{Path, PathBuf};

use flora_ui::{
    AlertProps, AlertTone, AvatarProps, AvatarSize, BadgeProps, BadgeTone, BreadcrumbItem,
    BreadcrumbsProps, ButtonProps, ButtonType, ButtonVariant, CardProps, CheckboxProps, ChipProps,
    ChipTone, ComponentError, DialogProps, DividerOrientation, DividerProps, EmptyStateProps,
    FieldProps, FormMethod, FormProps, Heading, HiddenInputProps, InputType, LinkProps,
    LinkVariant, ListKind, ListProps, MenuItem, MenuProps, PaginationLink, PaginationProps,
    ProgressProps, RadioGroupProps, RadioOption, SelectOption, SelectProps, SkeletonProps,
    SkeletonShape, SpinnerProps, SpinnerSize, StackDirection, StackGap, StackProps, StatProps,
    SwitchProps, TabItem, TableColumn, TableProps, TableRow, TabsProps, TextProps, TextTone,
    TextareaProps, ToastProps, ToastTone, TooltipProps, alert, avatar, badge, breadcrumbs, button,
    card, checkbox, chip, dialog, divider, empty_state, field, form, hidden_input, link, list,
    list_item, menu, pagination, progress, radio_group, select, skeleton, spinner, stack, stat,
    switch, table, tabs, text, textarea, toast, tooltip,
};
use render_contracts::{Element, RenderNode};
use view_id::NodeId;

/// Frozen component set of W6b: exactly the 33 public builders re-exported by
/// `flora_ui::lib.rs`, in alphabetical order. `tone_token` and
/// `valid_field_identifier` are helpers, not components.
const EXPECTED_COMPONENTS: [&str; 33] = [
    "alert",
    "avatar",
    "badge",
    "breadcrumbs",
    "button",
    "card",
    "checkbox",
    "chip",
    "dialog",
    "divider",
    "empty_state",
    "field",
    "form",
    "hidden_input",
    "link",
    "list",
    "list_item",
    "menu",
    "pagination",
    "progress",
    "radio_group",
    "select",
    "skeleton",
    "spinner",
    "stack",
    "stat",
    "switch",
    "table",
    "tabs",
    "text",
    "textarea",
    "toast",
    "tooltip",
];

/// Canonical sample per component: fixed props through the public builders,
/// no clock and no randomness.
type ComponentSample = fn() -> Result<Element, ComponentError>;

const COMPONENTS: &[(&str, ComponentSample)] = &[
    ("alert", build_alert),
    ("avatar", build_avatar),
    ("badge", build_badge),
    ("breadcrumbs", build_breadcrumbs),
    ("button", build_button),
    ("card", build_card),
    ("checkbox", build_checkbox),
    ("chip", build_chip),
    ("dialog", build_dialog),
    ("divider", build_divider),
    ("empty_state", build_empty_state),
    ("field", build_field),
    ("form", build_form),
    ("hidden_input", build_hidden_input),
    ("link", build_link),
    ("list", build_list),
    ("list_item", build_list_item),
    ("menu", build_menu),
    ("pagination", build_pagination),
    ("progress", build_progress),
    ("radio_group", build_radio_group),
    ("select", build_select),
    ("skeleton", build_skeleton),
    ("spinner", build_spinner),
    ("stack", build_stack),
    ("stat", build_stat),
    ("switch", build_switch),
    ("table", build_table),
    ("tabs", build_tabs),
    ("text", build_text),
    ("textarea", build_textarea),
    ("toast", build_toast),
    ("tooltip", build_tooltip),
];

fn node_id(key: &str) -> NodeId {
    NodeId::from_domain_key("component", key, 0)
}

fn build_alert() -> Result<Element, ComponentError> {
    alert(&AlertProps {
        tone: AlertTone::Error,
        title: Some("Cannot save".to_string()),
        ..AlertProps::new("Draft <16> & \"untitled\" was not saved.")
    })
}

fn build_alert_info() -> Result<Element, ComponentError> {
    alert(&AlertProps::new("Background sync finished."))
}

fn build_avatar() -> Result<Element, ComponentError> {
    avatar(&AvatarProps {
        image_url: Some("/media/avatar/ada.png".to_string()),
        size: AvatarSize::Large,
        ..AvatarProps::new("Ada Lovelace")
    })
}

fn build_avatar_initials() -> Result<Element, ComponentError> {
    avatar(&AvatarProps {
        initials: Some("AL".to_string()),
        size: AvatarSize::Small,
        ..AvatarProps::new("Ada Lovelace")
    })
}

fn build_badge() -> Result<Element, ComponentError> {
    badge(&BadgeProps {
        tone: BadgeTone::Accent,
        ..BadgeProps::new("12")
    })
}

fn build_badge_dot() -> Result<Element, ComponentError> {
    badge(&BadgeProps {
        tone: BadgeTone::Signal,
        dot: true,
        aria_label: Some("Online".to_string()),
        ..BadgeProps::new("")
    })
}

fn build_breadcrumbs() -> Result<Element, ComponentError> {
    let mut props = BreadcrumbsProps::new("Breadcrumb");
    props.items = vec![
        BreadcrumbItem::link("/", "Home"),
        BreadcrumbItem::link("/library", "Library"),
        BreadcrumbItem::current("Current"),
    ];
    breadcrumbs(&props)
}

fn build_button() -> Result<Element, ComponentError> {
    button(&ButtonProps {
        variant: ButtonVariant::Secondary,
        button_type: ButtonType::Submit,
        disabled: true,
        node_id: Some(node_id("button")),
        ..ButtonProps::new("Save & continue")
    })
}

fn build_card() -> Result<Element, ComponentError> {
    card(&CardProps {
        node_id: Some(node_id("card")),
        children: vec![RenderNode::Text("Card body".to_string())],
    })
}

fn build_checkbox() -> Result<Element, ComponentError> {
    checkbox(&CheckboxProps {
        value: Some("yes".to_string()),
        checked: true,
        hint: Some("Weekly digest.".to_string()),
        ..CheckboxProps::new("newsletter", "newsletter", "Subscribe")
    })
}

fn build_chip() -> Result<Element, ComponentError> {
    chip(&ChipProps {
        tone: ChipTone::Accent,
        ..ChipProps::new("Draft")
    })
}

fn build_dialog() -> Result<Element, ComponentError> {
    dialog(&DialogProps {
        title: Some("Delete message".to_string()),
        ..DialogProps::new("Delete confirmation", "This action cannot be undone.")
    })
}

fn build_divider() -> Result<Element, ComponentError> {
    divider(&DividerProps::new(DividerOrientation::Vertical))
}

fn build_divider_horizontal() -> Result<Element, ComponentError> {
    divider(&DividerProps::new(DividerOrientation::Horizontal))
}

fn build_empty_state() -> Result<Element, ComponentError> {
    empty_state(&EmptyStateProps {
        description: Some("Create the first item.".to_string()),
        ..EmptyStateProps::new("Nothing here yet")
    })
}

fn build_field() -> Result<Element, ComponentError> {
    field(&FieldProps {
        kind: InputType::Email,
        value: Some("ada@example.com".to_string()),
        required: true,
        autocomplete: Some("email".to_string()),
        hint: Some("Work address.".to_string()),
        error: Some("Enter a valid email.".to_string()),
        node_id: Some(node_id("field")),
        ..FieldProps::new("email", "email", "Email")
    })
}

fn build_form() -> Result<Element, ComponentError> {
    form(&FormProps {
        method: FormMethod::Post,
        aria_label: Some("Subscribe".to_string()),
        children: vec![RenderNode::Text("Form body".to_string())],
        ..FormProps::new("/subscribe?field=email&mode=compact")
    })
}

fn build_hidden_input() -> Result<Element, ComponentError> {
    hidden_input(&HiddenInputProps {
        name: "csrf_token".to_string(),
        value: "token-123".to_string(),
    })
}

fn build_link() -> Result<Element, ComponentError> {
    link(&LinkProps {
        variant: LinkVariant::Nav,
        current: true,
        ..LinkProps::new("/library", "Library")
    })
}

fn build_list() -> Result<Element, ComponentError> {
    list(&ListProps {
        kind: ListKind::Ordered,
        aria_label: Some("Steps".to_string()),
        aria_live: Some(" polite ".to_string()),
        plain: true,
        children: vec![
            list_item(vec![RenderNode::Text("First".to_string())])?.into(),
            list_item(vec![RenderNode::Text("Second".to_string())])?.into(),
        ],
        ..ListProps::default()
    })
}

fn build_list_item() -> Result<Element, ComponentError> {
    list_item(vec![RenderNode::Text("Item one".to_string())])
}

fn build_menu() -> Result<Element, ComponentError> {
    menu(&MenuProps::new(
        "Message actions",
        vec![MenuItem::new("Reply"), MenuItem::new("Delete").danger()],
    ))
}

fn build_pagination() -> Result<Element, ComponentError> {
    let mut props = PaginationProps::new("Pages");
    props.previous = Some(
        PaginationLink::new("/feed?page=1", "Previous").with_node_id(node_id("pagination-prev")),
    );
    props.next = Some(PaginationLink::new("/feed?page=3", "Next"));
    props.status = Some("2 / 3".to_string());
    props.class = "feed-pagination".to_string();
    props.node_id = Some(node_id("pagination"));
    pagination(&props)
}

fn build_progress() -> Result<Element, ComponentError> {
    progress(&ProgressProps {
        value: Some(35),
        ..ProgressProps::new("Upload progress")
    })
}

fn build_progress_indeterminate() -> Result<Element, ComponentError> {
    progress(&ProgressProps::new("Loading"))
}

fn build_radio_group() -> Result<Element, ComponentError> {
    let mut free = RadioOption::new("plan-free", "free", "Free");
    free.checked = true;
    radio_group(&RadioGroupProps::new(
        "Plan",
        "plan",
        vec![free, RadioOption::new("plan-pro", "pro", "Pro")],
    ))
}

fn build_select() -> Result<Element, ComponentError> {
    select(&SelectProps {
        options: vec![
            SelectOption {
                value: "ru".to_string(),
                label: "Russia".to_string(),
                selected: true,
                disabled: false,
            },
            SelectOption {
                value: "de".to_string(),
                label: "Germany".to_string(),
                selected: false,
                disabled: true,
            },
        ],
        required: true,
        hint: Some("Where you live.".to_string()),
        ..SelectProps::new("country", "country", "Country")
    })
}

fn build_skeleton() -> Result<Element, ComponentError> {
    skeleton(&SkeletonProps {
        class: "avatar-skeleton".to_string(),
        ..SkeletonProps::new(SkeletonShape::Circle)
    })
}

fn build_spinner() -> Result<Element, ComponentError> {
    spinner(&SpinnerProps {
        size: SpinnerSize::Small,
        ..SpinnerProps::new("Loading")
    })
}

fn build_stack() -> Result<Element, ComponentError> {
    stack(&StackProps {
        direction: StackDirection::Horizontal,
        gap: StackGap::Grid,
        children: vec![
            RenderNode::Text("Left".to_string()),
            RenderNode::Text("Right".to_string()),
        ],
    })
}

fn build_stat() -> Result<Element, ComponentError> {
    stat(&StatProps::new("1,284", "Visitors"))
}

fn build_switch() -> Result<Element, ComponentError> {
    switch(&SwitchProps {
        checked: true,
        ..SwitchProps::new("Notifications", "notifications")
    })
}

fn build_table() -> Result<Element, ComponentError> {
    table(&TableProps {
        columns: vec![TableColumn::new("Name"), TableColumn::new("Role")],
        rows: vec![TableRow::new(vec!["Ada".to_string(), "Admin".to_string()])],
        ..TableProps::new("Members")
    })
}

fn build_tabs() -> Result<Element, ComponentError> {
    tabs(&TabsProps::new(
        "Profile sections",
        vec![
            TabItem::new("tab-overview", "Overview").with_controls("panel-overview"),
            TabItem::new("tab-activity", "Activity").with_controls("panel-activity"),
        ],
        1,
    ))
}

fn build_text() -> Result<Element, ComponentError> {
    text(&TextProps {
        tone: TextTone::Secondary,
        heading: Some(Heading::H2),
        ..TextProps::new("Hello & welcome")
    })
}

fn build_textarea() -> Result<Element, ComponentError> {
    textarea(&TextareaProps {
        value: Some("Hello <bio> & \"status\"".to_string()),
        placeholder: Some("Tell us about yourself".to_string()),
        rows: 6,
        max_length: Some(280),
        required: true,
        hint: Some("Markdown supported.".to_string()),
        error: Some("Too long.".to_string()),
        ..TextareaProps::new("bio", "bio", "Bio")
    })
}

fn build_toast() -> Result<Element, ComponentError> {
    toast(&ToastProps {
        title: Some("Saved".to_string()),
        ..ToastProps::new(ToastTone::Success, "All changes are live.")
    })
}

fn build_toast_error() -> Result<Element, ComponentError> {
    toast(&ToastProps::new(ToastTone::Error, "Upload failed."))
}

fn build_tooltip() -> Result<Element, ComponentError> {
    tooltip(&TooltipProps::new("save-tip", "Save & close"))
}

// ---------------------------------------------------------------------------
// HTML serializer: public accessors only.
// ---------------------------------------------------------------------------

/// HTML void elements never carry children or a closing tag.
const VOID_TAGS: [&str; 13] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn render_node(node: &RenderNode, out: &mut String) {
    match node {
        RenderNode::Text(text) => out.push_str(&escape(text)),
        RenderNode::Element(element) => render_element(element, out),
    }
}

fn render_element(element: &Element, out: &mut String) {
    let tag = element.tag().as_str();
    out.push('<');
    out.push_str(tag);
    if !element.classes().is_empty() {
        out.push_str(" class=\"");
        out.push_str(&escape(&element.classes().join(" ")));
        out.push('"');
    }
    for (name, value) in element.attrs() {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        out.push_str(&escape(value));
        out.push('"');
    }
    if let Some(node_id) = element.node_id() {
        out.push_str(" data-flora-id=\"");
        out.push_str(&escape(&node_id.dom_attr()));
        out.push('"');
    }
    out.push('>');
    if VOID_TAGS.contains(&tag) {
        assert!(
            element.children().is_empty(),
            "void element <{tag}> must not have children"
        );
        return;
    }
    for child in element.children() {
        render_node(child, out);
    }
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

fn render_golden() -> String {
    let mut golden = String::new();
    for (index, (component, build)) in COMPONENTS.iter().enumerate() {
        if index > 0 {
            golden.push('\n');
        }
        golden.push_str("## ");
        golden.push_str(component);
        golden.push('\n');
        let element =
            build().unwrap_or_else(|error| panic!("{component}: sample must build: {error}"));
        let mut line = String::new();
        render_element(&element, &mut line);
        golden.push_str(&line);
        golden.push('\n');
    }
    golden
}

fn golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/component_html.txt")
}

fn read_golden(path: &Path) -> String {
    let raw = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "cannot read component golden at {}: {error}\n\
             regenerate with FLORA_UI_UPDATE_SNAPSHOTS=1 cargo test -p flora-ui --test component_artifacts",
            path.display()
        )
    });
    raw.replace("\r\n", "\n")
}

/// Index (1-based) of the first differing line plus both versions of it.
fn first_difference(generated: &str, stored: &str) -> Option<(usize, String, String)> {
    let generated_lines: Vec<&str> = generated.split('\n').collect();
    let stored_lines: Vec<&str> = stored.split('\n').collect();
    let total = generated_lines.len().max(stored_lines.len());
    for index in 0..total {
        let generated_line = generated_lines
            .get(index)
            .copied()
            .unwrap_or("<end of snapshot>");
        let stored_line = stored_lines
            .get(index)
            .copied()
            .unwrap_or("<end of golden>");
        if generated_line != stored_line {
            return Some((
                index + 1,
                generated_line.to_string(),
                stored_line.to_string(),
            ));
        }
    }
    None
}

/// Section (`## <component>`) that owns a differing line.
fn component_at(generated: &str, stored: &str, line: usize) -> String {
    let index = line.saturating_sub(1);
    for text in [generated, stored] {
        let lines: Vec<&str> = text.split('\n').collect();
        if let Some(component) = lines.get(index).and_then(|value| value.strip_prefix("## ")) {
            return component.to_string();
        }
        if let Some(component) = lines[..index.min(lines.len())]
            .iter()
            .rev()
            .find_map(|value| value.strip_prefix("## "))
        {
            return component.to_string();
        }
    }
    "<unknown>".to_string()
}

#[test]
fn component_html_snapshot_matches_golden() {
    let generated = render_golden();

    let names: Vec<&str> = COMPONENTS.iter().map(|(component, _)| *component).collect();
    assert_eq!(
        names, EXPECTED_COMPONENTS,
        "component snapshot set must match the frozen 33-component contract in alphabetical order"
    );
    assert!(
        generated.contains("data-flora-id=\""),
        "at least one canonical sample must carry a NodeId::from_domain_key(...) hydration id"
    );

    let path = golden_path();
    if std::env::var("FLORA_UI_UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        let parent = path
            .parent()
            .expect("component golden path always has a parent directory");
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("cannot create {}: {error}", parent.display()));
        fs::write(&path, generated.as_bytes())
            .unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
    }

    let stored = read_golden(&path);
    if stored == generated {
        return;
    }
    let Some((line, generated_line, stored_line)) = first_difference(&generated, &stored) else {
        panic!(
            "component_html golden differs without a line difference\n\
             regenerate with FLORA_UI_UPDATE_SNAPSHOTS=1 cargo test -p flora-ui --test component_artifacts"
        );
    };
    let component = component_at(&generated, &stored, line);
    panic!(
        "component_html golden mismatch at component `{component}` (line {line}):\n  \
         generated: {generated_line}\n  \
         stored:    {stored_line}\n\
         regenerate with FLORA_UI_UPDATE_SNAPSHOTS=1 cargo test -p flora-ui --test component_artifacts"
    );
}

// ---------------------------------------------------------------------------
// A11y matrix: static expectations per component, checked by tree walking.
// ---------------------------------------------------------------------------

/// One attribute/class expectation on an element found in the tree.
#[derive(Clone, Copy)]
enum Expect {
    /// Attribute present with exactly this value (empty value for boolean HTML attrs).
    Attr(&'static str, &'static str),
    /// Attribute present; the matrix pins presence, not the value.
    AttrPresent(&'static str),
    /// Attribute must be absent (for example, no explicit `role` on a native tag).
    AttrAbsent(&'static str),
    /// Class name present in the saved class list.
    Class(&'static str),
    /// Element carries no classes at all.
    NoClasses,
}

/// How a descendant is located: by tag, by tag plus attribute value, or by
/// tag plus class.
#[derive(Clone, Copy)]
enum Find {
    Tag(&'static str),
    Attr(&'static str, &'static str, &'static str),
    Class(&'static str, &'static str),
}

/// Descendant expectation: every match must satisfy `expect`, and the number of
/// matches must equal `count`.
struct Descendant {
    find: Find,
    expect: &'static [Expect],
    count: usize,
}

/// Second canonical state for roots whose role depends on props (tone,
/// orientation, value presence). Checked against its own expectations.
struct Alternate {
    label: &'static str,
    build: ComponentSample,
    root: &'static [Expect],
    descendants: &'static [Descendant],
}

/// One row of the a11y component matrix.
struct MatrixRow {
    component: &'static str,
    build: ComponentSample,
    root_tag: &'static str,
    root: &'static [Expect],
    descendants: &'static [Descendant],
    alternate: Option<Alternate>,
}

const NO_DESCENDANTS: &[Descendant] = &[];

const MATRIX: &[MatrixRow] = &[
    MatrixRow {
        component: "alert",
        build: build_alert,
        root_tag: "div",
        root: &[
            Expect::Class("flora-ui-alert"),
            Expect::Class("flora-ui-alert--error"),
            Expect::Attr("role", "alert"),
        ],
        descendants: &[
            Descendant {
                find: Find::Class("p", "flora-ui-alert__title"),
                expect: &[Expect::AttrAbsent("role")],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-alert__message"),
                expect: &[Expect::AttrAbsent("role")],
                count: 1,
            },
        ],
        alternate: Some(Alternate {
            label: "info tone",
            build: build_alert_info,
            root: &[
                Expect::Class("flora-ui-alert--info"),
                Expect::Attr("role", "status"),
            ],
            descendants: NO_DESCENDANTS,
        }),
    },
    MatrixRow {
        component: "avatar",
        build: build_avatar,
        root_tag: "span",
        root: &[
            Expect::Class("flora-ui-avatar--large"),
            Expect::Attr("role", "img"),
            Expect::Attr("aria-label", "Ada Lovelace"),
        ],
        descendants: &[Descendant {
            find: Find::Class("img", "flora-ui-avatar__image"),
            expect: &[
                Expect::Attr("src", "/media/avatar/ada.png"),
                Expect::Attr("alt", ""),
            ],
            count: 1,
        }],
        alternate: Some(Alternate {
            label: "initials fallback",
            build: build_avatar_initials,
            root: &[Expect::Attr("role", "img")],
            descendants: &[
                Descendant {
                    find: Find::Class("span", "flora-ui-avatar__initials"),
                    expect: &[Expect::Attr("aria-hidden", "true")],
                    count: 1,
                },
                Descendant {
                    find: Find::Tag("img"),
                    expect: &[],
                    count: 0,
                },
            ],
        }),
    },
    MatrixRow {
        component: "badge",
        build: build_badge,
        root_tag: "span",
        root: &[
            Expect::Class("flora-ui-badge--accent"),
            Expect::AttrAbsent("role"),
            Expect::AttrAbsent("aria-label"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: Some(Alternate {
            label: "dot badge",
            build: build_badge_dot,
            root: &[
                Expect::Class("flora-ui-badge--dot"),
                Expect::Attr("aria-label", "Online"),
                Expect::AttrAbsent("role"),
            ],
            descendants: NO_DESCENDANTS,
        }),
    },
    MatrixRow {
        component: "breadcrumbs",
        build: build_breadcrumbs,
        root_tag: "nav",
        root: &[
            Expect::Class("flora-ui-breadcrumbs"),
            Expect::Attr("aria-label", "Breadcrumb"),
        ],
        descendants: &[
            Descendant {
                find: Find::Class("ol", "flora-ui-breadcrumbs__list"),
                expect: &[Expect::AttrAbsent("role")],
                count: 1,
            },
            Descendant {
                find: Find::Class("a", "flora-ui-breadcrumbs__link"),
                expect: &[Expect::AttrPresent("href")],
                count: 2,
            },
            Descendant {
                find: Find::Class("span", "flora-ui-breadcrumbs__current"),
                expect: &[Expect::Attr("aria-current", "page")],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "button",
        build: build_button,
        root_tag: "button",
        root: &[
            Expect::Class("flora-ui-button--secondary"),
            Expect::Attr("type", "submit"),
            Expect::Attr("disabled", ""),
            Expect::Attr("aria-disabled", "true"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "card",
        build: build_card,
        root_tag: "section",
        root: &[
            Expect::Class("flora-ui-card"),
            Expect::AttrAbsent("role"),
            Expect::AttrAbsent("aria-label"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "checkbox",
        build: build_checkbox,
        root_tag: "div",
        root: &[Expect::Class("flora-ui-field"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Attr("input", "type", "checkbox"),
                expect: &[
                    Expect::Class("flora-ui-checkbox"),
                    Expect::Attr("id", "newsletter"),
                    Expect::Attr("name", "newsletter"),
                    Expect::Attr("checked", ""),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Class("label", "flora-ui-field__label"),
                expect: &[Expect::Attr("for", "newsletter")],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-field__hint"),
                expect: &[Expect::Attr("id", "newsletter-hint")],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "chip",
        build: build_chip,
        root_tag: "span",
        root: &[
            Expect::Class("flora-ui-chip--accent"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "dialog",
        build: build_dialog,
        root_tag: "div",
        root: &[
            Expect::Attr("role", "dialog"),
            Expect::Attr("aria-modal", "true"),
            Expect::Attr("aria-label", "Delete confirmation"),
        ],
        descendants: &[
            Descendant {
                find: Find::Class("p", "flora-ui-dialog__title"),
                expect: &[],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-dialog__body"),
                expect: &[Expect::AttrAbsent("role")],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "divider",
        build: build_divider,
        root_tag: "div",
        root: &[
            Expect::Attr("role", "separator"),
            Expect::Attr("aria-orientation", "vertical"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: Some(Alternate {
            label: "horizontal orientation",
            build: build_divider_horizontal,
            root: &[
                Expect::Attr("role", "separator"),
                Expect::Attr("aria-orientation", "horizontal"),
            ],
            descendants: NO_DESCENDANTS,
        }),
    },
    MatrixRow {
        component: "empty_state",
        build: build_empty_state,
        root_tag: "section",
        root: &[
            Expect::Class("flora-ui-empty-state"),
            Expect::AttrAbsent("role"),
        ],
        descendants: &[
            Descendant {
                find: Find::Class("h2", "flora-ui-empty-state__title"),
                expect: &[],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-empty-state__description"),
                expect: &[],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "field",
        build: build_field,
        root_tag: "div",
        root: &[Expect::Class("flora-ui-field"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Attr("input", "type", "email"),
                expect: &[
                    Expect::Class("flora-ui-input"),
                    Expect::Attr("id", "email"),
                    Expect::Attr("name", "email"),
                    Expect::Attr("aria-invalid", "true"),
                    Expect::Attr("aria-describedby", "email-hint email-error"),
                    Expect::Attr("required", ""),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Class("label", "flora-ui-field__label"),
                expect: &[Expect::Attr("for", "email")],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-field__hint"),
                expect: &[Expect::Attr("id", "email-hint")],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-field__error"),
                expect: &[
                    Expect::Attr("id", "email-error"),
                    Expect::Attr("role", "alert"),
                ],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "form",
        build: build_form,
        root_tag: "form",
        root: &[
            Expect::Attr("action", "/subscribe?field=email&mode=compact"),
            Expect::Attr("method", "post"),
            Expect::Attr("aria-label", "Subscribe"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "hidden_input",
        build: build_hidden_input,
        root_tag: "input",
        root: &[
            Expect::NoClasses,
            Expect::Attr("type", "hidden"),
            Expect::Attr("name", "csrf_token"),
            Expect::Attr("value", "token-123"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "link",
        build: build_link,
        root_tag: "a",
        root: &[
            Expect::Class("flora-ui-link--nav"),
            Expect::Attr("href", "/library"),
            Expect::Attr("aria-current", "page"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "list",
        build: build_list,
        root_tag: "ol",
        root: &[
            Expect::Class("flora-ui-list--plain"),
            Expect::Attr("aria-label", "Steps"),
            Expect::Attr("aria-live", "polite"),
            Expect::AttrAbsent("role"),
        ],
        descendants: &[Descendant {
            find: Find::Class("li", "flora-ui-list-item"),
            expect: &[],
            count: 2,
        }],
        alternate: None,
    },
    MatrixRow {
        component: "list_item",
        build: build_list_item,
        root_tag: "li",
        root: &[
            Expect::Class("flora-ui-list-item"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "menu",
        build: build_menu,
        root_tag: "div",
        root: &[
            Expect::Attr("role", "menu"),
            Expect::Attr("aria-label", "Message actions"),
        ],
        descendants: &[
            Descendant {
                find: Find::Class("button", "flora-ui-menu__item"),
                expect: &[
                    Expect::Attr("role", "menuitem"),
                    Expect::Attr("type", "button"),
                ],
                count: 2,
            },
            Descendant {
                find: Find::Class("button", "flora-ui-menu__item--danger"),
                expect: &[],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "pagination",
        build: build_pagination,
        root_tag: "nav",
        root: &[
            Expect::Class("feed-pagination"),
            Expect::Attr("aria-label", "Pages"),
            Expect::AttrAbsent("role"),
        ],
        descendants: &[
            Descendant {
                find: Find::Attr("a", "rel", "prev"),
                expect: &[
                    Expect::Class("flora-ui-pagination__link"),
                    Expect::AttrPresent("href"),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Attr("a", "rel", "next"),
                expect: &[Expect::AttrPresent("href")],
                count: 1,
            },
            Descendant {
                find: Find::Class("span", "flora-ui-pagination__status"),
                expect: &[],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "progress",
        build: build_progress,
        root_tag: "progress",
        root: &[
            Expect::Attr("aria-label", "Upload progress"),
            Expect::Attr("value", "35"),
            Expect::Attr("max", "100"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: Some(Alternate {
            label: "indeterminate",
            build: build_progress_indeterminate,
            root: &[
                Expect::Attr("aria-label", "Loading"),
                Expect::AttrAbsent("value"),
                Expect::AttrAbsent("max"),
            ],
            descendants: NO_DESCENDANTS,
        }),
    },
    MatrixRow {
        component: "radio_group",
        build: build_radio_group,
        root_tag: "div",
        root: &[
            Expect::Attr("role", "radiogroup"),
            Expect::Attr("aria-label", "Plan"),
        ],
        descendants: &[
            Descendant {
                find: Find::Attr("input", "type", "radio"),
                expect: &[
                    Expect::Class("flora-ui-radio"),
                    Expect::AttrPresent("id"),
                    Expect::Attr("name", "plan"),
                ],
                count: 2,
            },
            Descendant {
                find: Find::Class("label", "flora-ui-radio__label"),
                expect: &[Expect::AttrPresent("for")],
                count: 2,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "select",
        build: build_select,
        root_tag: "div",
        root: &[Expect::Class("flora-ui-field"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Class("select", "flora-ui-select"),
                expect: &[
                    Expect::Attr("id", "country"),
                    Expect::Attr("name", "country"),
                    Expect::Attr("required", ""),
                    Expect::AttrAbsent("role"),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Tag("option"),
                expect: &[Expect::AttrPresent("value")],
                count: 2,
            },
            Descendant {
                find: Find::Class("label", "flora-ui-field__label"),
                expect: &[Expect::Attr("for", "country")],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-field__hint"),
                expect: &[Expect::Attr("id", "country-hint")],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "skeleton",
        build: build_skeleton,
        root_tag: "span",
        root: &[
            Expect::Class("flora-ui-skeleton--circle"),
            Expect::Class("avatar-skeleton"),
            Expect::Attr("aria-hidden", "true"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "spinner",
        build: build_spinner,
        root_tag: "span",
        root: &[
            Expect::Attr("role", "status"),
            Expect::Attr("aria-label", "Loading"),
        ],
        descendants: &[Descendant {
            find: Find::Class("span", "flora-ui-spinner__ring"),
            expect: &[Expect::Attr("aria-hidden", "true")],
            count: 1,
        }],
        alternate: None,
    },
    MatrixRow {
        component: "stack",
        build: build_stack,
        root_tag: "div",
        root: &[
            Expect::Class("flora-ui-stack--horizontal"),
            Expect::Class("flora-ui-stack--gap-grid"),
            Expect::AttrAbsent("role"),
            Expect::AttrAbsent("aria-label"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "stat",
        build: build_stat,
        root_tag: "div",
        root: &[Expect::Class("flora-ui-stat"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Class("span", "flora-ui-stat__value"),
                expect: &[],
                count: 1,
            },
            Descendant {
                find: Find::Class("span", "flora-ui-stat__label"),
                expect: &[],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "switch",
        build: build_switch,
        root_tag: "label",
        root: &[Expect::Class("flora-ui-switch"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Attr("input", "role", "switch"),
                expect: &[
                    Expect::Class("flora-ui-switch__input"),
                    Expect::Attr("type", "checkbox"),
                    Expect::Attr("name", "notifications"),
                    Expect::Attr("checked", ""),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Class("span", "flora-ui-switch__track"),
                expect: &[Expect::Attr("aria-hidden", "true")],
                count: 1,
            },
            Descendant {
                find: Find::Class("span", "flora-ui-switch__label"),
                expect: &[],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "table",
        build: build_table,
        root_tag: "table",
        root: &[Expect::Class("flora-ui-table"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Class("caption", "flora-ui-table__caption"),
                expect: &[],
                count: 1,
            },
            Descendant {
                find: Find::Class("th", "flora-ui-table__head"),
                expect: &[Expect::Attr("scope", "col")],
                count: 2,
            },
            Descendant {
                find: Find::Class("td", "flora-ui-table__cell"),
                expect: &[],
                count: 2,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "tabs",
        build: build_tabs,
        root_tag: "div",
        root: &[Expect::Class("flora-ui-tabs"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Class("div", "flora-ui-tabs__list"),
                expect: &[
                    Expect::Attr("role", "tablist"),
                    Expect::Attr("aria-label", "Profile sections"),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Attr("button", "id", "tab-overview"),
                expect: &[
                    Expect::Class("flora-ui-tabs__tab"),
                    Expect::Attr("type", "button"),
                    Expect::Attr("role", "tab"),
                    Expect::Attr("aria-selected", "false"),
                    Expect::Attr("aria-controls", "panel-overview"),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Attr("button", "id", "tab-activity"),
                expect: &[
                    Expect::Class("flora-ui-tabs__tab--active"),
                    Expect::Attr("role", "tab"),
                    Expect::Attr("aria-selected", "true"),
                    Expect::Attr("aria-controls", "panel-activity"),
                ],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "text",
        build: build_text,
        root_tag: "h2",
        root: &[
            Expect::Class("flora-ui-text--secondary"),
            Expect::AttrAbsent("role"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
    MatrixRow {
        component: "textarea",
        build: build_textarea,
        root_tag: "div",
        root: &[Expect::Class("flora-ui-field"), Expect::AttrAbsent("role")],
        descendants: &[
            Descendant {
                find: Find::Class("textarea", "flora-ui-textarea"),
                expect: &[
                    Expect::Class("flora-ui-input"),
                    Expect::Attr("id", "bio"),
                    Expect::Attr("name", "bio"),
                    Expect::Attr("rows", "6"),
                    Expect::Attr("maxlength", "280"),
                    Expect::Attr("aria-invalid", "true"),
                    Expect::Attr("aria-describedby", "bio-hint bio-error"),
                    Expect::Attr("required", ""),
                ],
                count: 1,
            },
            Descendant {
                find: Find::Class("label", "flora-ui-field__label"),
                expect: &[Expect::Attr("for", "bio")],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-field__error"),
                expect: &[
                    Expect::Attr("id", "bio-error"),
                    Expect::Attr("role", "alert"),
                ],
                count: 1,
            },
        ],
        alternate: None,
    },
    MatrixRow {
        component: "toast",
        build: build_toast,
        root_tag: "div",
        root: &[
            Expect::Class("flora-ui-toast--success"),
            Expect::Attr("role", "status"),
        ],
        descendants: &[
            Descendant {
                find: Find::Class("p", "flora-ui-toast__title"),
                expect: &[],
                count: 1,
            },
            Descendant {
                find: Find::Class("p", "flora-ui-toast__message"),
                expect: &[],
                count: 1,
            },
        ],
        alternate: Some(Alternate {
            label: "error tone",
            build: build_toast_error,
            root: &[
                Expect::Class("flora-ui-toast--error"),
                Expect::Attr("role", "alert"),
            ],
            descendants: NO_DESCENDANTS,
        }),
    },
    MatrixRow {
        component: "tooltip",
        build: build_tooltip,
        root_tag: "span",
        root: &[
            Expect::Class("flora-ui-tooltip"),
            Expect::Attr("role", "tooltip"),
            Expect::Attr("id", "save-tip"),
        ],
        descendants: NO_DESCENDANTS,
        alternate: None,
    },
];

fn attr_value<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    element
        .attrs()
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn matches(element: &Element, find: Find) -> bool {
    match find {
        Find::Tag(tag) => element.tag().as_str() == tag,
        Find::Attr(tag, name, value) => {
            element.tag().as_str() == tag && attr_value(element, name) == Some(value)
        }
        Find::Class(tag, class) => {
            element.tag().as_str() == tag
                && element.classes().iter().any(|existing| existing == class)
        }
    }
}

fn describe(find: Find) -> String {
    match find {
        Find::Tag(tag) => format!("<{tag}>"),
        Find::Attr(tag, name, value) => format!("<{tag} {name}=\"{value}\">"),
        Find::Class(tag, class) => format!("<{tag} class=\"{class}\">"),
    }
}

fn collect_matching<'a>(element: &'a Element, find: Find, found: &mut Vec<&'a Element>) {
    if matches(element, find) {
        found.push(element);
    }
    for child in element.children() {
        if let RenderNode::Element(child) = child {
            collect_matching(child, find, found);
        }
    }
}

fn check_expectations(
    element: &Element,
    expectations: &[Expect],
    context: &str,
    failures: &mut Vec<String>,
) {
    for expectation in expectations {
        let result = match *expectation {
            Expect::Attr(name, value) => match attr_value(element, name) {
                Some(actual) if actual == value => Ok(()),
                Some(actual) => Err(format!("expected {name}=\"{value}\", got \"{actual}\"")),
                None => Err(format!("expected {name}=\"{value}\", attribute absent")),
            },
            Expect::AttrPresent(name) => match attr_value(element, name) {
                Some(_) => Ok(()),
                None => Err(format!("expected attribute {name}, absent")),
            },
            Expect::AttrAbsent(name) => match attr_value(element, name) {
                Some(actual) => Err(format!("expected no {name}, got \"{actual}\"")),
                None => Ok(()),
            },
            Expect::Class(class) => {
                if element.classes().iter().any(|existing| existing == class) {
                    Ok(())
                } else {
                    Err(format!(
                        "expected class {class}, got class list {:?}",
                        element.classes()
                    ))
                }
            }
            Expect::NoClasses => {
                if element.classes().is_empty() {
                    Ok(())
                } else {
                    Err(format!("expected no classes, got {:?}", element.classes()))
                }
            }
        };
        if let Err(failure) = result {
            failures.push(format!("{context}: {failure}"));
        }
    }
}

fn check_state(
    label: &str,
    build: ComponentSample,
    root_tag: &str,
    root: &[Expect],
    descendants: &[Descendant],
    failures: &mut Vec<String>,
) {
    let element = match build() {
        Ok(element) => element,
        Err(error) => {
            failures.push(format!("{label}: sample failed to build: {error}"));
            return;
        }
    };
    if element.tag().as_str() != root_tag {
        failures.push(format!(
            "{label}: expected root <{root_tag}>, got <{}>",
            element.tag().as_str()
        ));
    }
    check_expectations(&element, root, &format!("{label} root"), failures);
    for descendant in descendants {
        let mut found = Vec::new();
        collect_matching(&element, descendant.find, &mut found);
        let context = format!("{label} {}", describe(descendant.find));
        if found.len() != descendant.count {
            failures.push(format!(
                "{context}: expected {} match(es), found {}",
                descendant.count,
                found.len()
            ));
        }
        for child in found {
            check_expectations(child, descendant.expect, &context, failures);
        }
    }
}

#[test]
fn component_a11y_matrix() {
    let matrix_names: Vec<&str> = MATRIX.iter().map(|row| row.component).collect();
    assert_eq!(
        matrix_names, EXPECTED_COMPONENTS,
        "a11y matrix must cover the frozen 33-component contract in alphabetical order"
    );

    let mut failures = Vec::new();
    for row in MATRIX {
        check_state(
            row.component,
            row.build,
            row.root_tag,
            row.root,
            row.descendants,
            &mut failures,
        );
        if let Some(alternate) = &row.alternate {
            check_state(
                &format!("{} [{}]", row.component, alternate.label),
                alternate.build,
                row.root_tag,
                alternate.root,
                alternate.descendants,
                &mut failures,
            );
        }
    }
    assert!(
        failures.is_empty(),
        "a11y component matrix failures ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The checked-in matrix document must list exactly the frozen component set in
/// the same order, so the evidence cannot drift away from the executable matrix.
#[test]
fn a11y_matrix_doc_lists_every_component() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../documents/plan/flora_ui_a11y_matrix.md");
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let names: Vec<&str> = raw
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("| `")?;
            let (name, _) = rest.split_once('`')?;
            Some(name)
        })
        .collect();
    assert_eq!(
        names, EXPECTED_COMPONENTS,
        "a11y matrix document must list the frozen 33 components in alphabetical order"
    );
}
