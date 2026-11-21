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
            Self::ListItem => "li",
            Self::Button => "button",
            Self::Anchor => "a",
            Self::Image => "img",
            Self::Form => "form",
            Self::Label => "label",
            Self::Input => "input",
        }
    }
}

/// One rendered page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    title: String,
    lang: String,
    dir: Direction,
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

    /// Appends a body node.
    pub fn push(&mut self, node: impl Into<RenderNode>) {
        self.body.push(node.into());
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
}
