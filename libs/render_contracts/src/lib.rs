#![forbid(unsafe_code)]
//! Host-neutral render seam between the app view and the HTTP/SSR pipeline.
//!
//! App views build a [`Page`] from [`RenderNode`]s; `apps/_shared/server`
//! implements [`ViewRenderer`] and owns the actual HTML/SSR encoding. User text
//! is carried as [`RenderNode::Text`] and must be escaped by the renderer;
//! attributes are validated here, and CSP-relevant `style` / `data-flora-id`
//! attributes cannot be set directly (`flora-ui::style_props` and
//! [`Element::hydration_root`] are the only paths).
//!
//! This crate is host-neutral: no DOM, no HTTP, no business logic.

use std::fmt;

use thiserror::Error;
use view_id::NodeId;

/// Document direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Left-to-right.
    Ltr,
    /// Right-to-left.
    Rtl,
}

impl Direction {
    /// `dir` attribute value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ltr => "ltr",
            Self::Rtl => "rtl",
        }
    }
}

/// HTML tags allowed for the Stage 2B scaffold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// `<main>`
    Main,
    /// `<section>`
    Section,
    /// `<article>`
    Article,
    /// `<header>`
    Header,
    /// `<footer>`
    Footer,
    /// `<nav>`
    Nav,
    /// `<div>`
    Div,
    /// `<span>`
    Span,
    /// `<p>`
    Paragraph,
    /// `<h1>`
    Heading1,
    /// `<h2>`
    Heading2,
    /// `<h3>`
    Heading3,
    /// `<ul>`
    List,
    /// `<ol>`
    OrderedList,
    /// `<li>`
    ListItem,
    /// `<button>`
    Button,
    /// `<a>`
    Anchor,
    /// `<img>`
    Image,
    /// `<form>`
    Form,
    /// `<label>`
    Label,
    /// `<input>`
    Input,
    /// `<textarea>`
    Textarea,
    /// `<select>`
    Select,
    /// `<option>`
    Option,
    /// `<table>`
    Table,
    /// `<caption>`
    Caption,
    /// `<thead>`
    TableHead,
    /// `<tbody>`
    TableBody,
    /// `<tr>`
    TableRow,
    /// `<th>`
    TableHeader,
    /// `<td>`
    TableCell,
    /// `<progress>`
    Progress,
}

impl Tag {
    /// Lower-case tag name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Section => "section",
            Self::Article => "article",
            Self::Header => "header",
            Self::Footer => "footer",
            Self::Nav => "nav",
            Self::Div => "div",
            Self::Span => "span",
            Self::Paragraph => "p",
            Self::Heading1 => "h1",
            Self::Heading2 => "h2",
            Self::Heading3 => "h3",
            Self::List => "ul",
            Self::OrderedList => "ol",
            Self::ListItem => "li",
            Self::Button => "button",
            Self::Anchor => "a",
            Self::Image => "img",
            Self::Form => "form",
            Self::Label => "label",
            Self::Input => "input",
            Self::Textarea => "textarea",
            Self::Select => "select",
            Self::Option => "option",
            Self::Table => "table",
            Self::Caption => "caption",
            Self::TableHead => "thead",
            Self::TableBody => "tbody",
            Self::TableRow => "tr",
            Self::TableHeader => "th",
            Self::TableCell => "td",
            Self::Progress => "progress",
        }
    }
}

/// One rendered page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    title: String,
    lang: String,
    dir: Direction,
    head: Vec<HeadTag>,
    body: Vec<RenderNode>,
}

impl Page {
    /// Builds a page with a non-empty title and a valid BCP-47-ish language tag.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] when the title is empty or the language tag is
    /// malformed.
    pub fn new(
        title: impl Into<String>,
        lang: impl Into<String>,
        dir: Direction,
    ) -> Result<Self, RenderError> {
        let title = title.into();
        let lang = lang.into();
        if title.trim().is_empty() {
            return Err(RenderError::EmptyTitle);
        }
        if !valid_lang(&lang) {
            return Err(RenderError::InvalidLang(lang));
        }
        Ok(Self {
            title,
            lang,
            dir,
            head: Vec::new(),
            body: Vec::new(),
        })
    }

    /// Page title (escaped by the renderer).
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Language tag.
    #[must_use]
    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// Document direction.
    #[must_use]
    pub const fn dir(&self) -> Direction {
        self.dir
    }

    /// Body nodes.
    #[must_use]
    pub fn body(&self) -> &[RenderNode] {
        &self.body
    }

    /// Additional `<head>` entries in insertion order.
    #[must_use]
    pub fn head(&self) -> &[HeadTag] {
        &self.head
    }

    /// Appends a validated `<head>` entry.
    pub fn push_head(&mut self, tag: HeadTag) {
        self.head.push(tag);
    }

    /// Appends a validated `<head>` entry (builder form).
    #[must_use]
    pub fn with_head(mut self, tag: HeadTag) -> Self {
        self.head.push(tag);
        self
    }

    /// Appends a body node.
    pub fn push(&mut self, node: impl Into<RenderNode>) {
        self.body.push(node.into());
    }
}

/// One validated `<head>` entry owned by the view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadTag {
    kind: HeadKind,
    content: String,
    hreflang: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HeadKind {
    MetaName(String),
    MetaProperty(String),
    Link {
        rel: String,
        href: String,
    },
    Script {
        integrity: String,
        data: Vec<(String, String)>,
    },
}

/// Borrowed view of a [`HeadTag`] for renderers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadTagRef<'a> {
    /// `<meta name="..." content="...">`
    MetaName {
        /// Meta name.
        name: &'a str,
        /// Meta content.
        content: &'a str,
    },
    /// `<meta property="..." content="...">`
    MetaProperty {
        /// OpenGraph property.
        property: &'a str,
        /// Meta content.
        content: &'a str,
    },
    /// `<link rel="..." href="...">`
    Link {
        /// Link relation.
        rel: &'a str,
        /// Link target.
        href: &'a str,
        /// Optional `hreflang`.
        hreflang: Option<&'a str>,
    },
    /// `<script src="..." integrity="..." defer></script>`
    Script {
        /// Same-origin script URL.
        src: &'a str,
        /// Subresource-integrity metadata.
        integrity: &'a str,
        /// Validated `data-*` attributes (hash pin, entry ABI).
        data: &'a [(String, String)],
    },
}

impl HeadTag {
    /// Builds a `<meta name=...>` entry.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] for a malformed name or control characters in
    /// the content.
    pub fn meta_name(
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Result<Self, RenderError> {
        let name = name.into();
        if !valid_head_name(&name) {
            return Err(RenderError::InvalidAttrName(name));
        }
        Ok(Self {
            kind: HeadKind::MetaName(name),
            content: valid_head_content(content.into())?,
            hreflang: None,
        })
    }

    /// Builds a `<meta property=...>` entry.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] for a malformed property or control characters
    /// in the content.
    pub fn meta_property(
        property: impl Into<String>,
        content: impl Into<String>,
    ) -> Result<Self, RenderError> {
        let property = property.into();
        if !valid_head_property(&property) {
            return Err(RenderError::InvalidAttrName(property));
        }
        Ok(Self {
            kind: HeadKind::MetaProperty(property),
            content: valid_head_content(content.into())?,
            hreflang: None,
        })
    }

    /// Builds a `<link rel=... href=...>` entry.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] for a malformed relation or a target that is not
    /// an `http(s)` URL or a same-origin absolute path.
    pub fn link(rel: impl Into<String>, href: impl Into<String>) -> Result<Self, RenderError> {
        let rel = rel.into();
        let href = href.into();
        if !valid_head_name(&rel) {
            return Err(RenderError::InvalidAttrName(rel));
        }
        if !valid_href(&href) {
            return Err(RenderError::InvalidAttrValue(href));
        }
        Ok(Self {
            kind: HeadKind::Link { rel, href },
            content: String::new(),
            hreflang: None,
        })
    }

    /// Builds a deferred, same-origin classic script entry with SRI metadata.
    ///
    /// The shell emits no inline scripts: the loader is an external file pinned
    /// by `integrity` and the document CSP allows it through `'self'`.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::InvalidAttrValue`] for a target that is not a
    /// same-origin absolute path or for malformed SRI metadata.
    pub fn script(
        src: impl Into<String>,
        integrity: impl Into<String>,
    ) -> Result<Self, RenderError> {
        let src = src.into();
        let integrity = integrity.into();
        if !valid_script_src(&src) {
            return Err(RenderError::InvalidAttrValue(src));
        }
        if !valid_integrity(&integrity) {
            return Err(RenderError::InvalidAttrValue(integrity));
        }
        Ok(Self {
            kind: HeadKind::Script {
                integrity,
                data: Vec::new(),
            },
            content: src,
            hreflang: None,
        })
    }

    /// Adds one `data-*` attribute to a script entry.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::InvalidAttrName`] for a name that is not
    /// `data-…` lowercase, [`RenderError::InvalidAttrValue`] for control
    /// characters or a duplicate name, and [`RenderError::InvalidAttrValue`]
    /// when the entry is not a script.
    pub fn with_data(
        mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<Self, RenderError> {
        let name = name.into();
        let value = value.into();
        if !valid_data_name(&name) {
            return Err(RenderError::InvalidAttrName(name));
        }
        if value.chars().any(char::is_control) {
            return Err(RenderError::InvalidAttrValue(name));
        }
        match &mut self.kind {
            HeadKind::Script { data, .. } => {
                if data.iter().any(|(existing, _)| existing == &name) {
                    return Err(RenderError::DuplicateAttr(name));
                }
                data.push((name, value));
                Ok(self)
            }
            _ => Err(RenderError::InvalidAttrValue(name)),
        }
    }

    /// Adds `hreflang` to a link entry.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::InvalidLang`] for a malformed language tag or
    /// [`RenderError::InvalidAttrValue`] when the entry is not a link.
    pub fn with_hreflang(mut self, lang: impl Into<String>) -> Result<Self, RenderError> {
        let lang = lang.into();
        if !valid_lang(&lang) {
            return Err(RenderError::InvalidLang(lang));
        }
        if !matches!(self.kind, HeadKind::Link { .. }) {
            return Err(RenderError::InvalidAttrValue("hreflang".to_string()));
        }
        self.hreflang = Some(lang);
        Ok(self)
    }

    /// Borrowed representation for the host renderer.
    #[must_use]
    pub fn tag(&self) -> HeadTagRef<'_> {
        match &self.kind {
            HeadKind::MetaName(name) => HeadTagRef::MetaName {
                name,
                content: &self.content,
            },
            HeadKind::MetaProperty(property) => HeadTagRef::MetaProperty {
                property,
                content: &self.content,
            },
            HeadKind::Link { rel, href } => HeadTagRef::Link {
                rel,
                href,
                hreflang: self.hreflang.as_deref(),
            },
            HeadKind::Script { integrity, data } => HeadTagRef::Script {
                src: &self.content,
                integrity,
                data,
            },
        }
    }
}

/// One body node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderNode {
    /// Element with validated attributes and children.
    Element(Element),
    /// User or catalog text; escaping belongs to the renderer.
    Text(String),
}

impl From<Element> for RenderNode {
    fn from(element: Element) -> Self {
        Self::Element(element)
    }
}

/// Element with validated class names and attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    tag: Tag,
    classes: Vec<String>,
    attrs: Vec<(String, String)>,
    node_id: Option<NodeId>,
    children: Vec<RenderNode>,
}

impl Element {
    /// Creates an empty element.
    #[must_use]
    pub fn new(tag: Tag) -> Self {
        Self {
            tag,
            classes: Vec::new(),
            attrs: Vec::new(),
            node_id: None,
            children: Vec::new(),
        }
    }

    /// Tag.
    #[must_use]
    pub const fn tag(&self) -> Tag {
        self.tag
    }

    /// Class names.
    #[must_use]
    pub fn classes(&self) -> &[String] {
        &self.classes
    }

    /// Attributes (never `style`, `data-flora-id` or event handlers).
    #[must_use]
    pub fn attrs(&self) -> &[(String, String)] {
        &self.attrs
    }

    /// Hydration root id emitted as `data-flora-id`.
    #[must_use]
    pub const fn node_id(&self) -> Option<NodeId> {
        self.node_id
    }

    /// Children.
    #[must_use]
    pub fn children(&self) -> &[RenderNode] {
        &self.children
    }

    /// Adds a class name.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::InvalidClass`] for empty or non-identifier names.
    pub fn class(mut self, class: impl Into<String>) -> Result<Self, RenderError> {
        let class = class.into();
        if !valid_class(&class) {
            return Err(RenderError::InvalidClass(class));
        }
        self.classes.push(class);
        Ok(self)
    }

    /// Adds an attribute.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] for malformed names, duplicate names, control
    /// characters, and the CSP/`hydration`-owned names.
    pub fn attr(
        mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<Self, RenderError> {
        let name = name.into();
        let value = value.into();
        if !valid_attr_name(&name) {
            return Err(RenderError::InvalidAttrName(name));
        }
        if is_reserved_attr(&name) {
            return Err(RenderError::ReservedAttr(name));
        }
        if value.chars().any(char::is_control) {
            return Err(RenderError::InvalidAttrValue(name));
        }
        if self.attrs.iter().any(|(existing, _)| existing == &name) {
            return Err(RenderError::DuplicateAttr(name));
        }
        self.attrs.push((name, value));
        Ok(self)
    }

    /// Marks this element as a hydration root.
    #[must_use]
    pub fn hydration_root(mut self, id: NodeId) -> Self {
        self.node_id = Some(id);
        self
    }

    /// Appends a child node.
    #[must_use]
    pub fn child(mut self, node: impl Into<RenderNode>) -> Self {
        self.children.push(node.into());
        self
    }

    /// Appends a text child.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.children.push(RenderNode::Text(text.into()));
        self
    }
}

/// Host-owned renderer (HTML/SSR implementation lands in `apps/_shared/server`).
pub trait ViewRenderer {
    /// Rendered output.
    type Output;
    /// Renderer error.
    type Error;

    /// Renders one page.
    ///
    /// # Errors
    ///
    /// Renderer-specific encoding/output failures.
    fn render(&mut self, page: &Page) -> Result<Self::Output, Self::Error>;
}

/// Validation error for the view contract.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RenderError {
    /// The page title is empty.
    #[error("page title must not be empty")]
    EmptyTitle,
    /// The language tag is malformed.
    #[error("invalid page lang {0:?}")]
    InvalidLang(String),
    /// The class name is malformed.
    #[error("invalid class {0:?}")]
    InvalidClass(String),
    /// The attribute name is malformed.
    #[error("invalid attribute name {0:?}")]
    InvalidAttrName(String),
    /// The attribute is owned by CSP/hydration and cannot be set directly.
    #[error("reserved attribute {0:?}")]
    ReservedAttr(String),
    /// The attribute value contains control characters.
    #[error("invalid attribute value for {0:?}")]
    InvalidAttrValue(String),
    /// The attribute was already set.
    #[error("duplicate attribute {0:?}")]
    DuplicateAttr(String),
}

impl fmt::Display for Tag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

fn valid_lang(lang: &str) -> bool {
    if lang.is_empty() || lang.len() > 35 {
        return false;
    }
    let mut segments = lang.split('-');
    let Some(primary) = segments.next() else {
        return false;
    };
    if primary.len() < 2 || !primary.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return false;
    }
    segments
        .all(|segment| !segment.is_empty() && segment.chars().all(|ch| ch.is_ascii_alphanumeric()))
}

fn valid_class(class: &str) -> bool {
    let mut chars = class.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn valid_attr_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn valid_head_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn valid_head_property(property: &str) -> bool {
    !property.is_empty()
        && property
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | ':'))
}

fn valid_head_content(content: String) -> Result<String, RenderError> {
    if content.chars().any(char::is_control) {
        return Err(RenderError::InvalidAttrValue(content));
    }
    Ok(content)
}

fn valid_href(href: &str) -> bool {
    if href.is_empty()
        || href.chars().any(char::is_control)
        || href.chars().any(char::is_whitespace)
    {
        return false;
    }
    href.starts_with("https://")
        || href.starts_with("http://")
        || (href.starts_with('/') && !href.starts_with("//"))
}

/// Scripts are shell-owned assets only: same-origin absolute paths, never a
/// protocol-relative or external URL.
fn valid_script_src(src: &str) -> bool {
    !src.is_empty()
        && !src.chars().any(char::is_control)
        && !src.chars().any(char::is_whitespace)
        && src.starts_with('/')
        && !src.starts_with("//")
}

fn valid_integrity(integrity: &str) -> bool {
    let Some(digest) = integrity
        .strip_prefix("sha256-")
        .or_else(|| integrity.strip_prefix("sha384-"))
        .or_else(|| integrity.strip_prefix("sha512-"))
    else {
        return false;
    };
    integrity.len() <= 200
        && !digest.is_empty()
        && digest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '='))
}

fn valid_data_name(name: &str) -> bool {
    name.len() > 5
        && name.starts_with("data-")
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn is_reserved_attr(name: &str) -> bool {
    name == "style" || name == "data-flora-id" || name.starts_with("on")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DebugRenderer {
        seen: Vec<(String, Option<NodeId>, String)>,
    }

    impl ViewRenderer for DebugRenderer {
        type Output = Vec<(String, Option<NodeId>, String)>;
        type Error = ();

        fn render(&mut self, page: &Page) -> Result<Self::Output, Self::Error> {
            walk(page.body(), &mut self.seen);
            Ok(std::mem::take(&mut self.seen))
        }
    }

    fn walk(nodes: &[RenderNode], seen: &mut Vec<(String, Option<NodeId>, String)>) {
        for node in nodes {
            match node {
                RenderNode::Text(text) => seen.push(("text".to_string(), None, text.clone())),
                RenderNode::Element(element) => {
                    seen.push((
                        element.tag().as_str().to_string(),
                        element.node_id(),
                        element.classes().join(" "),
                    ));
                    walk(element.children(), seen);
                }
            }
        }
    }

    #[test]
    fn page_and_element_validate_contract() {
        assert_eq!(
            Page::new("", "en", Direction::Ltr),
            Err(RenderError::EmptyTitle)
        );
        assert!(matches!(
            Page::new("Flora", "not a lang", Direction::Ltr),
            Err(RenderError::InvalidLang(_))
        ));
        let page = Page::new("Flora", "pt-BR", Direction::Ltr).expect("valid page");
        assert_eq!(page.lang(), "pt-BR");

        let element = Element::new(Tag::Button)
            .class("flora-ui-button")
            .expect("class")
            .attr("type", "button")
            .expect("attr");
        assert_eq!(element.classes(), ["flora-ui-button"]);
        assert_eq!(
            element.attrs(),
            [("type".to_string(), "button".to_string())]
        );

        assert!(matches!(
            Element::new(Tag::Div).class("bad class"),
            Err(RenderError::InvalidClass(_))
        ));
        assert!(matches!(
            Element::new(Tag::Div).attr("style", "color: red"),
            Err(RenderError::ReservedAttr(_))
        ));
        assert!(matches!(
            Element::new(Tag::Div).attr("onclick", "x()"),
            Err(RenderError::ReservedAttr(_))
        ));
        assert!(matches!(
            Element::new(Tag::Div).attr("data-flora-id", "1"),
            Err(RenderError::ReservedAttr(_))
        ));
        assert!(matches!(
            Element::new(Tag::Div)
                .attr("aria-label", "x")
                .expect("first")
                .attr("aria-label", "y"),
            Err(RenderError::DuplicateAttr(_))
        ));
    }

    #[test]
    fn hydration_root_and_text_are_rendered_in_order() {
        let id = NodeId::from_domain_key("message", "conversation-uuid-1", 0);
        let mut page = Page::new("Flora", "ru", Direction::Ltr).expect("page");
        page.push(
            Element::new(Tag::Main)
                .hydration_root(id)
                .child(Element::new(Tag::Paragraph).text("Привет")),
        );

        let mut renderer = DebugRenderer { seen: Vec::new() };
        let seen = renderer.render(&page).expect("render");
        assert_eq!(
            seen,
            vec![
                ("main".to_string(), Some(id), String::new()),
                ("p".to_string(), None, String::new()),
                ("text".to_string(), None, "Привет".to_string()),
            ]
        );
        assert_eq!(id.dom_attr(), id.to_string());
    }

    #[test]
    fn rtl_direction_is_exposed() {
        assert_eq!(Direction::Rtl.as_str(), "rtl");
        assert_eq!(Direction::Ltr.as_str(), "ltr");
        assert_eq!(Tag::Paragraph.as_str(), "p");
    }

    #[test]
    fn head_tags_validate_and_keep_insertion_order() {
        let description = HeadTag::meta_name("description", "Latest posts").expect("description");
        let canonical =
            HeadTag::link("canonical", "https://social.flora-s.net/feed").expect("canonical");
        let og_title = HeadTag::meta_property("og:title", "Feed").expect("og");
        let alternate = HeadTag::link("alternate", "/feed")
            .expect("alternate")
            .with_hreflang("ru-RU")
            .expect("hreflang");

        let mut page = Page::new("Feed", "en", Direction::Ltr).expect("page");
        page.push_head(description);
        page.push_head(canonical);
        page.push_head(og_title);
        page.push_head(alternate);
        assert_eq!(page.head().len(), 4);
        assert!(matches!(
            page.head()[0].tag(),
            HeadTagRef::MetaName {
                name: "description",
                content: "Latest posts"
            }
        ));
        assert!(matches!(
            page.head()[1].tag(),
            HeadTagRef::Link {
                rel: "canonical",
                href: "https://social.flora-s.net/feed",
                hreflang: None
            }
        ));
        assert!(matches!(
            page.head()[3].tag(),
            HeadTagRef::Link {
                rel: "alternate",
                href: "/feed",
                hreflang: Some("ru-RU")
            }
        ));
    }

    #[test]
    fn script_head_tag_is_same_origin_and_sri_pinned() {
        let script = HeadTag::script("/flora-assets/abc/flora_entry.js", "sha384-abc123+/=")
            .expect("script");
        assert!(matches!(
            script.tag(),
            HeadTagRef::Script {
                src: "/flora-assets/abc/flora_entry.js",
                integrity: "sha384-abc123+/=",
                data: _
            }
        ));

        for src in [
            "https://cdn.example/x.js",
            "//evil.example/x.js",
            "relative.js",
            "/has space.js",
            "",
        ] {
            assert!(
                matches!(
                    HeadTag::script(src, "sha384-abc"),
                    Err(RenderError::InvalidAttrValue(_))
                ),
                "{src}"
            );
        }
        for integrity in ["", "sha1-abc", "sha384-", "sha384-ab c", "md5-abc"] {
            assert!(
                matches!(
                    HeadTag::script("/flora-assets/x.js", integrity),
                    Err(RenderError::InvalidAttrValue(_))
                ),
                "{integrity}"
            );
        }
        let script = HeadTag::script("/x.js", "sha384-abc").expect("script");
        assert!(matches!(
            script.with_hreflang("en"),
            Err(RenderError::InvalidAttrValue(_))
        ));

        let pinned = HeadTag::script("/x.js", "sha384-abc")
            .expect("script")
            .with_data("data-flora-wasm-sha256", "deadbeef")
            .expect("data");
        assert!(matches!(
            pinned.clone().with_data("data-flora-wasm-sha256", "x"),
            Err(RenderError::DuplicateAttr(_))
        ));
        for name in ["sha256", "data-", "data-Flora", "data-x y", "onclick"] {
            assert!(
                matches!(
                    pinned.clone().with_data(name, "x"),
                    Err(RenderError::InvalidAttrName(_))
                ),
                "{name}"
            );
        }
        let meta = HeadTag::meta_name("description", "x").expect("meta");
        assert!(matches!(
            meta.with_data("data-x", "y"),
            Err(RenderError::InvalidAttrValue(_))
        ));
    }

    #[test]
    fn head_tags_reject_malformed_input() {
        assert!(matches!(
            HeadTag::meta_name("bad name", "x"),
            Err(RenderError::InvalidAttrName(_))
        ));
        assert!(matches!(
            HeadTag::meta_property("OG:Title", "x"),
            Err(RenderError::InvalidAttrName(_))
        ));
        assert!(matches!(
            HeadTag::meta_name("description", "line\nbreak"),
            Err(RenderError::InvalidAttrValue(_))
        ));
        for href in ["javascript:alert(1)", "//evil.example/x", "/has space", ""] {
            assert!(
                matches!(
                    HeadTag::link("canonical", href),
                    Err(RenderError::InvalidAttrValue(_))
                ),
                "{href}"
            );
        }
        let meta = HeadTag::meta_name("description", "x").expect("meta");
        assert!(matches!(
            meta.with_hreflang("en"),
            Err(RenderError::InvalidAttrValue(_))
        ));
        let link = HeadTag::link("alternate", "/feed").expect("link");
        assert!(matches!(
            link.with_hreflang("not a lang"),
            Err(RenderError::InvalidLang(_))
        ));
    }

    #[test]
    fn ordered_lists_are_part_of_the_tag_set() {
        assert_eq!(Tag::OrderedList.as_str(), "ol");
    }

    #[test]
    fn form_control_tags_are_part_of_the_tag_set() {
        assert_eq!(Tag::Textarea.as_str(), "textarea");
        assert_eq!(Tag::Select.as_str(), "select");
        assert_eq!(Tag::Option.as_str(), "option");
    }

    #[test]
    fn progress_tag_is_part_of_the_tag_set() {
        assert_eq!(Tag::Progress.as_str(), "progress");
    }

    #[test]
    fn table_tags_are_part_of_the_tag_set() {
        assert_eq!(Tag::Table.as_str(), "table");
        assert_eq!(Tag::Caption.as_str(), "caption");
        assert_eq!(Tag::TableHead.as_str(), "thead");
        assert_eq!(Tag::TableBody.as_str(), "tbody");
        assert_eq!(Tag::TableRow.as_str(), "tr");
        assert_eq!(Tag::TableHeader.as_str(), "th");
        assert_eq!(Tag::TableCell.as_str(), "td");
    }

    #[test]
    fn table_elements_serialize_in_document_order() {
        let mut page = Page::new("Flora", "en", Direction::Ltr).expect("page");
        page.push(
            Element::new(Tag::Table)
                .class("flora-ui-table")
                .expect("class")
                .child(
                    Element::new(Tag::Caption)
                        .class("flora-ui-table__caption")
                        .expect("caption class")
                        .text("Members"),
                )
                .child(
                    Element::new(Tag::TableHead).child(
                        Element::new(Tag::TableRow).child(
                            Element::new(Tag::TableHeader)
                                .attr("scope", "col")
                                .expect("scope"),
                        ),
                    ),
                )
                .child(
                    Element::new(Tag::TableBody)
                        .child(Element::new(Tag::TableRow).child(Element::new(Tag::TableCell))),
                ),
        );

        let mut renderer = DebugRenderer { seen: Vec::new() };
        let seen = renderer.render(&page).expect("render");
        assert_eq!(
            seen,
            vec![
                ("table".to_string(), None, "flora-ui-table".to_string()),
                (
                    "caption".to_string(),
                    None,
                    "flora-ui-table__caption".to_string()
                ),
                ("text".to_string(), None, "Members".to_string()),
                ("thead".to_string(), None, String::new()),
                ("tr".to_string(), None, String::new()),
                ("th".to_string(), None, String::new()),
                ("tbody".to_string(), None, String::new()),
                ("tr".to_string(), None, String::new()),
                ("td".to_string(), None, String::new()),
            ]
        );
    }
}
