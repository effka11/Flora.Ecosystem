//! Pure allowlist rewriter for upstream HTML (`web-upstream-trust.md` §3, W7a2).
//!
//! The shell trusts Next.js for *content markup* and never for executable
//! content. This module turns an upstream document into a sanitized **content
//! fragment**: the shell owns the document skeleton (`<html>`, `<head>`, charset,
//! CSP nonce, hydration JSON) and the asset pipeline, so upstream `<head>`
//! metadata is not proxied (P4-1b owns head/SEO rendering).
//!
//! The boundary is [`ammonia`] (html5ever, the reference HTML5 parser) because a
//! hand-written tokenizer cannot pass the required corpus: mXSS, SVG/MathML
//! namespace confusion, encoded attributes, malformed nesting. Three properties
//! hold in code:
//!
//! 1. Only allowlisted tags/attributes survive; `script`/`style`/`iframe`/
//!    `object`/`embed`/`base`/`meta`/`link`/`svg`/`math`/`template`/`noscript`
//!    are dropped together with their subtree, inline handler/`style`/`srcdoc`
//!    attributes are not allowlisted, and URL schemes are limited to
//!    [`ALLOWED_URL_SCHEMES`].
//! 2. Every output is re-read by [`verify_sanitized`], a strict reader for the
//!    serializer's subset; an unexpected construct fails closed instead of being
//!    forwarded.
//! 3. There is no pass-through path: [`rewrite_fragment`] either returns a
//!    verified fragment or a [`RewriteError`] that maps to `503`/maintenance.
//!
//! Streaming with backpressure, the p95 CPU budget and the proxy wiring are
//! `server-ref`/live-stack work ([`budgets.md`](../../../../documents/perf/budgets.md));
//! `Document::write_to` already serializes without an intermediate DOM copy, and
//! [`RewriteLimits`] lets the live proxy bound the input without inventing a
//! policy number here.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use ammonia::{Builder as AmmoniaBuilder, UrlRelative};
use http::StatusCode;
use thiserror::Error;

/// Prefix applied to upstream `id` values so upstream markup cannot shadow the
/// shell's own element ids (`__flora_snapshot`, hydration roots).
pub const CONTENT_ID_PREFIX: &str = "f-";

/// `rel` value applied to every upstream link.
pub const LINK_REL: &str = "noreferrer";

/// URL schemes allowed on `href`/`src`/`cite`/`action`.
///
/// `javascript:` and `data:` are absent by construction (CSP `csp.md` §2 also
/// forbids `data:` images for user content).
pub const ALLOWED_URL_SCHEMES: &[&str] = &["http", "https", "mailto", "tel"];

/// Attributes never accepted on upstream markup, even if a policy mistake
/// widened the per-tag table. Checked by [`verify_sanitized`].
pub const FORBIDDEN_ATTRIBUTES: &[&str] = &[
    "crossorigin",
    "formaction",
    "integrity",
    "is",
    "nonce",
    "ping",
    "referrerpolicy",
    "srcdoc",
    "style",
];

/// Tags kept in upstream content: the ammonia default set plus form controls.
pub const ALLOWED_CONTENT_TAGS: &[&str] = &[
    "a",
    "abbr",
    "acronym",
    "area",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "blockquote",
    "br",
    "button",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "data",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "i",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "map",
    "mark",
    "nav",
    "ol",
    "optgroup",
    "option",
    "p",
    "pre",
    "q",
    "rp",
    "rt",
    "rtc",
    "ruby",
    "s",
    "samp",
    "select",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];

/// Tags removed **with their whole subtree**.
///
/// Foreign content (`svg`, `math`) is dropped rather than namespace-translated,
/// which is what closes the SVG/MathML confusion class; `template`/`noscript`
/// drop their contents because a re-parse could re-interpret them.
pub const DROPPED_CONTENT_TAGS: &[&str] = &[
    "applet",
    "embed",
    "frame",
    "frameset",
    "iframe",
    "math",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "plaintext",
    "script",
    "style",
    "svg",
    "template",
    "title",
    "xmp",
];

/// Attributes allowed on any allowlisted tag.
pub const GENERIC_ATTRIBUTES: &[&str] = &["dir", "id", "lang", "title"];

/// Attribute prefixes allowed on any allowlisted tag (accessibility only).
pub const GENERIC_ATTRIBUTE_PREFIXES: &[&str] = &["aria-"];

/// HTML void elements; the serializer emits no end tag for them.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// URL-ish attributes whose value is scheme-checked.
const URL_ATTRIBUTES: &[&str] = &["action", "cite", "href", "src"];

/// Input size bound. The live proxy passes the real limit; the rewriter itself
/// does not invent one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RewriteLimits {
    /// Maximum accepted input length in bytes; `None` means unbounded.
    pub max_input_bytes: Option<usize>,
}

impl RewriteLimits {
    /// Limits the input to `max_input_bytes`.
    #[must_use]
    pub const fn with_max_input_bytes(max_input_bytes: usize) -> Self {
        Self {
            max_input_bytes: Some(max_input_bytes),
        }
    }
}

/// Telemetry about what the rewriter saw and dropped. Detection is a raw
/// substring scan: it is diagnostic only, never a security decision.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RewriteReport {
    /// Dangerous constructs detected in the raw upstream input.
    pub constructs: BTreeSet<&'static str>,
    /// Raw input length in bytes.
    pub input_bytes: usize,
    /// Sanitized output length in bytes.
    pub output_bytes: usize,
}

impl RewriteReport {
    /// Whether the raw input carried `construct` (see [`DANGEROUS_CONSTRUCTS`]).
    #[must_use]
    pub fn detects(&self, construct: &str) -> bool {
        self.constructs.contains(construct)
    }
}

/// Construct names reported by [`RewriteReport`].
pub const DANGEROUS_CONSTRUCTS: &[&str] = &[
    "base",
    "data-url",
    "embed",
    "foreign-content",
    "iframe",
    "inline-handler",
    "inline-style",
    "javascript-url",
    "link",
    "meta",
    "noscript",
    "object",
    "script",
    "srcdoc",
    "style",
    "template",
];

/// Rewriter failure. Every variant maps to maintenance (`503`); forwarding the
/// upstream bytes is never an option.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RewriteError {
    /// Upstream body is not valid UTF-8.
    #[error("upstream html is not valid utf-8")]
    InvalidEncoding,
    /// Upstream body exceeds the configured bound.
    #[error("upstream html is {actual} bytes, limit is {limit}")]
    TooLarge {
        /// Configured bound.
        limit: usize,
        /// Observed length.
        actual: usize,
    },
    /// Upstream did not send `text/html`.
    #[error("unsupported upstream content type {0:?}")]
    UnsupportedContentType(String),
    /// Serialization failed.
    #[error("upstream html serialization: {0}")]
    Serialize(String),
    /// The sanitized output is not in the serializer's expected subset.
    #[error("sanitized output is not readable: {0}")]
    MalformedSanitizedOutput(#[from] ScanError),
    /// The sanitized output still carries executable content.
    #[error("sanitized output still carries {0}")]
    ResidualExecutable(String),
}

impl RewriteError {
    /// HTTP status for the failure: maintenance, never a raw pass-through.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

/// Sanitized content fragment plus telemetry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewrittenFragment {
    /// Sanitized HTML fragment, ready for the shell's document skeleton.
    pub html: String,
    /// What the raw input carried.
    pub report: RewriteReport,
}

/// Sanitizer configuration: the allowlist and the underlying builder.
pub struct UpstreamHtmlPolicy {
    sanitizer: AmmoniaBuilder<'static>,
    tags: HashSet<&'static str>,
    tag_attributes: HashMap<&'static str, HashSet<&'static str>>,
    generic_attributes: HashSet<&'static str>,
}

impl UpstreamHtmlPolicy {
    /// Shell policy for upstream content.
    ///
    /// Construction is cheap; the proxy builds it once and reuses it.
    #[must_use]
    pub fn shell_default() -> Self {
        let tags: HashSet<&'static str> = ALLOWED_CONTENT_TAGS.iter().copied().collect();
        let generic_attributes: HashSet<&'static str> =
            GENERIC_ATTRIBUTES.iter().copied().collect();
        let tag_attributes = {
            // `tag_attributes` replaces the sane defaults, so start from them and
            // add the form-control tables on top.
            let mut merged = AmmoniaBuilder::default().clone_tag_attributes();
            merged.extend(form_tag_attributes());
            merged
        };
        let mut sanitizer = AmmoniaBuilder::default();
        sanitizer
            .tags(tags.clone())
            .clean_content_tags(DROPPED_CONTENT_TAGS.iter().copied().collect())
            .url_schemes(ALLOWED_URL_SCHEMES.iter().copied().collect())
            .url_relative(UrlRelative::PassThrough)
            .link_rel(Some(LINK_REL))
            .strip_comments(true)
            .id_prefix(Some(CONTENT_ID_PREFIX))
            .generic_attributes(generic_attributes.clone())
            .add_generic_attribute_prefixes(GENERIC_ATTRIBUTE_PREFIXES)
            .tag_attributes(tag_attributes.clone())
            .attribute_filter(rewrite_attribute);
        Self {
            sanitizer,
            tags,
            tag_attributes,
            generic_attributes,
        }
    }

    /// Whether `tag` survives the rewriter.
    #[must_use]
    pub fn allows_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }

    /// Whether `attribute` survives on `tag`.
    #[must_use]
    pub fn allows_attribute(&self, tag: &str, attribute: &str) -> bool {
        self.generic_attributes.contains(attribute)
            || GENERIC_ATTRIBUTE_PREFIXES
                .iter()
                .any(|prefix| attribute.starts_with(prefix))
            || self
                .tag_attributes
                .get(tag)
                .is_some_and(|attributes| attributes.contains(attribute))
    }
}

impl std::fmt::Debug for UpstreamHtmlPolicy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UpstreamHtmlPolicy")
            .field("tags", &self.tags.len())
            .field("tag_attributes", &self.tag_attributes.len())
            .field("generic_attributes", &self.generic_attributes)
            .finish_non_exhaustive()
    }
}

/// Per-tag attribute allowlist for forms and the default HTML set.
fn form_tag_attributes() -> HashMap<&'static str, HashSet<&'static str>> {
    let mut map: HashMap<&'static str, HashSet<&'static str>> = HashMap::new();
    let mut add = |tag: &'static str, attributes: &[&'static str]| {
        map.insert(tag, attributes.iter().copied().collect());
    };
    add("form", &["action", "enctype", "method", "name"]);
    add(
        "input",
        &[
            "accept",
            "alt",
            "autocomplete",
            "checked",
            "disabled",
            "inputmode",
            "max",
            "maxlength",
            "min",
            "minlength",
            "multiple",
            "name",
            "pattern",
            "placeholder",
            "readonly",
            "required",
            "size",
            "step",
            "type",
            "value",
        ],
    );
    add("button", &["disabled", "name", "type", "value"]);
    add(
        "select",
        &["disabled", "multiple", "name", "required", "size"],
    );
    add("option", &["disabled", "label", "selected", "value"]);
    add("optgroup", &["disabled", "label"]);
    add(
        "textarea",
        &[
            "cols",
            "disabled",
            "maxlength",
            "minlength",
            "name",
            "placeholder",
            "readonly",
            "required",
            "rows",
        ],
    );
    add("label", &["for"]);
    add("fieldset", &["disabled", "name"]);
    add("legend", &[]);
    map
}

/// Rewrites `attribute` values that reference upstream `id`s.
fn rewrite_attribute<'a>(element: &str, attribute: &str, value: &'a str) -> Option<Cow<'a, str>> {
    if element == "label"
        && attribute == "for"
        && !value.is_empty()
        && !value.starts_with(CONTENT_ID_PREFIX)
    {
        return Some(Cow::Owned(format!("{CONTENT_ID_PREFIX}{value}")));
    }
    Some(Cow::Borrowed(value))
}

/// Whether an upstream response may be rewritten.
#[must_use]
pub fn is_rewritable_content_type(content_type: &str) -> bool {
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    essence == "text/html"
}

/// Rewrites a UTF-8 upstream body into a verified content fragment.
///
/// # Errors
///
/// Returns [`RewriteError`] when the input is too large, the sanitizer output is
/// unreadable or still executable, or serialization fails.
pub fn rewrite_fragment(
    html: &str,
    policy: &UpstreamHtmlPolicy,
    limits: RewriteLimits,
) -> Result<RewrittenFragment, RewriteError> {
    if let Some(limit) = limits.max_input_bytes
        && html.len() > limit
    {
        return Err(RewriteError::TooLarge {
            limit,
            actual: html.len(),
        });
    }
    let mut report = RewriteReport {
        constructs: detect_constructs(html),
        input_bytes: html.len(),
        output_bytes: 0,
    };
    let document = policy.sanitizer.clean(html);
    let mut bytes = Vec::with_capacity(html.len());
    if let Err(error) = document.write_to(&mut bytes) {
        return Err(RewriteError::Serialize(error.to_string()));
    }
    let fragment = String::from_utf8(bytes)
        .map_err(|_| RewriteError::Serialize("sanitizer emitted non-utf8".to_string()))?;
    verify_sanitized(policy, &fragment)?;
    report.output_bytes = fragment.len();
    Ok(RewrittenFragment {
        html: fragment,
        report,
    })
}

/// Rewrites a raw upstream body, rejecting anything that is not UTF-8
/// `text/html`.
///
/// # Errors
///
/// Returns [`RewriteError`] for a wrong content type, invalid encoding or the
/// failures of [`rewrite_fragment`].
pub fn rewrite_body(
    body: &[u8],
    content_type: &str,
    policy: &UpstreamHtmlPolicy,
    limits: RewriteLimits,
) -> Result<RewrittenFragment, RewriteError> {
    if !is_rewritable_content_type(content_type) {
        return Err(RewriteError::UnsupportedContentType(
            content_type.to_string(),
        ));
    }
    let html = std::str::from_utf8(body).map_err(|_| RewriteError::InvalidEncoding)?;
    rewrite_fragment(html, policy, limits)
}

/// Re-reads sanitized output and rejects anything outside the policy.
///
/// # Errors
///
/// Returns [`RewriteError::MalformedSanitizedOutput`] when the output is not in
/// the serializer's subset, and [`RewriteError::ResidualExecutable`] when a
/// forbidden tag, attribute or URL survives.
pub fn verify_sanitized(policy: &UpstreamHtmlPolicy, fragment: &str) -> Result<(), RewriteError> {
    for element in scan_elements(fragment)? {
        if !policy.allows_tag(&element.name) {
            return Err(RewriteError::ResidualExecutable(format!(
                "tag <{}>",
                element.name
            )));
        }
        for (name, value) in &element.attributes {
            let lower = name.to_ascii_lowercase();
            // `link_rel` is injected by the sanitizer on every `<a>`; the
            // upstream value was dropped, so only the injected value is valid.
            if lower == "rel" && element.name == "a" {
                if value == LINK_REL {
                    continue;
                }
                return Err(RewriteError::ResidualExecutable(
                    "upstream rel on <a>".to_string(),
                ));
            }
            if lower.starts_with("on") {
                return Err(RewriteError::ResidualExecutable(format!(
                    "inline handler {lower} on <{}>",
                    element.name
                )));
            }
            if FORBIDDEN_ATTRIBUTES.contains(&lower.as_str()) {
                return Err(RewriteError::ResidualExecutable(format!(
                    "attribute {lower} on <{}>",
                    element.name
                )));
            }
            if !policy.allows_attribute(&element.name, &lower) {
                return Err(RewriteError::ResidualExecutable(format!(
                    "attribute {lower} on <{}>",
                    element.name
                )));
            }
            if URL_ATTRIBUTES.contains(&lower.as_str()) {
                verify_url(&lower, value)?;
            }
        }
    }
    Ok(())
}

fn verify_url(attribute: &str, value: &str) -> Result<(), RewriteError> {
    if value.trim() != value {
        return Err(RewriteError::ResidualExecutable(format!(
            "{attribute} value carries leading or trailing whitespace"
        )));
    }
    let Some(scheme) = url_scheme(value) else {
        return Ok(());
    };
    if ALLOWED_URL_SCHEMES
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    {
        return Ok(());
    }
    Err(RewriteError::ResidualExecutable(format!(
        "{attribute} uses scheme {scheme}"
    )))
}

/// Scheme of an absolute URL, `None` for relative references.
fn url_scheme(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b':' {
            return (index > 0).then(|| &value[..index]);
        }
        if matches!(byte, b'/' | b'?' | b'#') {
            return None;
        }
        if index == 0 {
            if !byte.is_ascii_alphabetic() {
                return None;
            }
        } else if !(byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')) {
            return None;
        }
        index += 1;
    }
    None
}

/// Element seen by [`scan_elements`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScannedElement {
    /// Lowercase tag name.
    pub name: String,
    /// Decoded attributes in document order.
    pub attributes: Vec<(String, String)>,
    /// Number of open ancestor elements at the start tag.
    pub depth: usize,
}

/// Strict reader for the subset the HTML serializer emits: lowercase tag names,
/// double-quoted attributes, the five standard entities, balanced end tags.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ScanError {
    /// Input ended inside a tag.
    #[error("unexpected end of sanitized html")]
    UnexpectedEnd,
    /// A construct outside the serializer's subset (`<!…`, `<?…`, `/>`, …).
    #[error("unsupported construct in sanitized html")]
    UnsupportedConstruct,
    /// Tag name is empty or not lowercase ASCII.
    #[error("invalid tag name in sanitized html")]
    InvalidTagName,
    /// Attribute name is empty or outside the allowed charset.
    #[error("invalid attribute name in sanitized html")]
    InvalidAttributeName,
    /// Attribute without `="…"`.
    #[error("attribute without a double-quoted value in sanitized html")]
    UnquotedAttribute,
    /// Raw `<`/`>` inside an attribute value.
    #[error("unescaped markup inside an attribute value")]
    UnescapedAttribute,
    /// Entity outside the five the serializer emits.
    #[error("unsupported entity in sanitized html")]
    UnsupportedEntity,
    /// End tag does not match the open element.
    #[error("mismatched end tag in sanitized html")]
    MismatchedEndTag,
    /// Element left open at the end.
    #[error("unclosed element in sanitized html")]
    UnclosedElement,
}

/// Reads the sanitized subset into a flat element list.
///
/// # Errors
///
/// Returns [`ScanError`] for anything outside the serializer's subset; callers
/// fail closed.
pub(crate) fn scan_elements(html: &str) -> Result<Vec<ScannedElement>, ScanError> {
    let bytes = html.as_bytes();
    let mut elements = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'<' => {
                index += 1;
                if index >= bytes.len() {
                    return Err(ScanError::UnexpectedEnd);
                }
                if bytes[index] == b'/' {
                    index += 1;
                    let start = index;
                    index = scan_name(bytes, index)?;
                    let name = &html[start..index];
                    if *bytes.get(index).unwrap_or(&0) != b'>' {
                        return Err(ScanError::UnsupportedConstruct);
                    }
                    index += 1;
                    if stack.pop().as_deref() != Some(name) {
                        return Err(ScanError::MismatchedEndTag);
                    }
                } else if bytes[index].is_ascii_lowercase() {
                    let start = index;
                    index = scan_name(bytes, index)?;
                    let name = html[start..index].to_string();
                    let mut attributes = Vec::new();
                    loop {
                        match bytes.get(index) {
                            None => return Err(ScanError::UnexpectedEnd),
                            Some(b'>') => {
                                index += 1;
                                break;
                            }
                            Some(b' ') => {
                                index += 1;
                                let attribute_start = index;
                                index = scan_attribute_name(bytes, index)?;
                                let attribute = html[attribute_start..index].to_string();
                                if *bytes.get(index).unwrap_or(&0) != b'=' {
                                    return Err(ScanError::UnquotedAttribute);
                                }
                                index += 1;
                                if *bytes.get(index).unwrap_or(&0) != b'"' {
                                    return Err(ScanError::UnquotedAttribute);
                                }
                                index += 1;
                                let value_start = index;
                                index = scan_attribute_value(bytes, index)?;
                                let value = decode_entities(&html[value_start..index])?;
                                if *bytes.get(index).unwrap_or(&0) != b'"' {
                                    return Err(ScanError::UnquotedAttribute);
                                }
                                index += 1;
                                attributes.push((attribute, value));
                            }
                            Some(_) => return Err(ScanError::UnsupportedConstruct),
                        }
                    }
                    let is_void = VOID_ELEMENTS.contains(&name.as_str());
                    elements.push(ScannedElement {
                        name: name.clone(),
                        attributes,
                        depth: stack.len(),
                    });
                    if !is_void {
                        stack.push(name);
                    }
                } else {
                    return Err(ScanError::UnsupportedConstruct);
                }
            }
            b'&' => {
                index = skip_entity(bytes, index)?;
            }
            _ => index += 1,
        }
    }
    if stack.is_empty() {
        Ok(elements)
    } else {
        Err(ScanError::UnclosedElement)
    }
}

fn scan_name(bytes: &[u8], mut index: usize) -> Result<usize, ScanError> {
    let start = index;
    while let Some(byte) = bytes.get(index) {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' {
            index += 1;
        } else {
            break;
        }
    }
    if index == start {
        return Err(ScanError::InvalidTagName);
    }
    Ok(index)
}

fn scan_attribute_name(bytes: &[u8], mut index: usize) -> Result<usize, ScanError> {
    let start = index;
    while let Some(byte) = bytes.get(index) {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b':')
        {
            index += 1;
        } else {
            break;
        }
    }
    if index == start {
        return Err(ScanError::InvalidAttributeName);
    }
    Ok(index)
}

fn scan_attribute_value(bytes: &[u8], mut index: usize) -> Result<usize, ScanError> {
    while let Some(byte) = bytes.get(index) {
        match byte {
            b'"' => return Ok(index),
            b'<' | b'>' => return Err(ScanError::UnescapedAttribute),
            b'&' => index = skip_entity(bytes, index)?,
            _ => index += 1,
        }
    }
    Err(ScanError::UnexpectedEnd)
}

/// Advances past one entity, validating it is one of the five the serializer
/// emits.
fn skip_entity(bytes: &[u8], index: usize) -> Result<usize, ScanError> {
    let rest = &bytes[index..];
    for entity in ["&amp;", "&lt;", "&gt;", "&quot;", "&nbsp;"] {
        if rest.starts_with(entity.as_bytes()) {
            return Ok(index + entity.len());
        }
    }
    Err(ScanError::UnsupportedEntity)
}

fn decode_entities(raw: &str) -> Result<String, ScanError> {
    if !raw.contains('&') {
        return Ok(raw.to_string());
    }
    let mut decoded = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(position) = rest.find('&') {
        decoded.push_str(&rest[..position]);
        let entity = &rest[position..];
        let (character, consumed) = if entity.starts_with("&amp;") {
            ('&', 5)
        } else if entity.starts_with("&lt;") {
            ('<', 4)
        } else if entity.starts_with("&gt;") {
            ('>', 4)
        } else if entity.starts_with("&quot;") {
            ('"', 6)
        } else if entity.starts_with("&nbsp;") {
            ('\u{a0}', 6)
        } else {
            return Err(ScanError::UnsupportedEntity);
        };
        decoded.push(character);
        rest = &entity[consumed..];
    }
    decoded.push_str(rest);
    Ok(decoded)
}

/// Raw-input telemetry: which dangerous constructs the upstream tried to send.
fn detect_constructs(html: &str) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    for (marker, name) in [
        ("<script", "script"),
        ("<style", "style"),
        ("<iframe", "iframe"),
        ("<object", "object"),
        ("<embed", "embed"),
        ("<base", "base"),
        ("<meta", "meta"),
        ("<link", "link"),
        ("<svg", "foreign-content"),
        ("<math", "foreign-content"),
        ("<template", "template"),
        ("<noscript", "noscript"),
        ("javascript:", "javascript-url"),
        ("data:", "data-url"),
        ("srcdoc", "srcdoc"),
        ("style=", "inline-style"),
        ("http-equiv", "meta"),
    ] {
        if contains_ignore_ascii_case(html, marker) {
            found.insert(name);
        }
    }
    if has_inline_handler(html) {
        found.insert("inline-handler");
    }
    found
}

fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

/// Detects `on*=` attribute syntax without a regex dependency.
fn has_inline_handler(html: &str) -> bool {
    let bytes = html.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        let preceded_by_boundary = index == 0
            || matches!(
                bytes[index - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b'<' | b'"' | b'\''
            );
        if preceded_by_boundary
            && (bytes[index] | 0x20) == b'o'
            && (bytes[index + 1] | 0x20) == b'n'
        {
            let mut cursor = index + 2;
            while cursor < bytes.len() && bytes[cursor].is_ascii_alphabetic() {
                cursor += 1;
            }
            if cursor > index + 2 && bytes.get(cursor) == Some(&b'=') {
                return true;
            }
        }
        index += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> UpstreamHtmlPolicy {
        UpstreamHtmlPolicy::shell_default()
    }

    fn rewrite(html: &str) -> RewrittenFragment {
        rewrite_fragment(html, &policy(), RewriteLimits::default()).expect("rewrite")
    }

    fn assert_no_executables(html: &str) {
        let lower = html.to_ascii_lowercase();
        for marker in [
            "<script",
            "<style",
            "<iframe",
            "<object",
            "<embed",
            "<base",
            "<meta",
            "<link",
            "<svg",
            "<math",
            "<template",
            "<noscript",
            "onerror",
            "onload",
            "onclick",
            "javascript:",
            "data:",
            "srcdoc",
            "style=",
        ] {
            assert!(!lower.contains(marker), "{marker} survived: {html}");
        }
    }

    #[test]
    fn keeps_structure_text_and_links() {
        let output = rewrite(
            "<article><h2 id=title>Hello</h2><p>Body <strong>bold</strong> <em>em</em></p>\
             <a href=\"/feed\" title=\"feed\">feed</a></article>",
        );
        assert!(
            output.html.contains("<h2 id=\"f-title\">Hello</h2>"),
            "{}",
            output.html
        );
        assert!(output.html.contains("<strong>bold</strong>"));
        assert!(
            output
                .html
                .contains("<a href=\"/feed\" title=\"feed\" rel=\"noreferrer\">")
        );
        assert_eq!(output.report.output_bytes, output.html.len());
    }

    #[test]
    fn drops_executable_elements_with_their_subtree() {
        let output = rewrite(
            "<div>keep<script>alert(1)</script><style>p{color:red}</style>\
             <iframe src=\"https://evil.example\">fallback</iframe>\
             <object data=\"x\">obj</object><embed src=\"x\">\
             <base href=\"https://evil.example/\"><meta http-equiv=\"refresh\" content=\"0;url=https://evil.example\">\
             <link rel=\"preload\" href=\"/x.js\"><svg><a href=\"javascript:alert(1)\">x</a></svg>\
             <math><mtext><img src=\"/x\" onerror=\"alert(1)\"></mtext></math></div>",
        );
        assert!(output.html.contains("keep"));
        assert!(!output.html.contains("fallback"), "{}", output.html);
        assert!(!output.html.contains("obj"), "{}", output.html);
        assert_no_executables(&output.html);
        assert!(output.report.detects("script"));
        assert!(output.report.detects("iframe"));
        assert!(output.report.detects("meta"));
        assert!(output.report.detects("foreign-content"));
    }

    #[test]
    fn drops_inline_handlers_style_and_srcdoc() {
        let output = rewrite(
            "<p onclick=\"x()\" style=\"color:red\" class=\"c\">t</p>\
             <iframe srcdoc=\"<script>alert(1)</script>\"></iframe>",
        );
        assert_eq!(output.html, "<p>t</p>");
        assert!(output.report.detects("inline-handler"));
        assert!(output.report.detects("inline-style"));
        assert!(output.report.detects("srcdoc"));
    }

    #[test]
    fn url_schemes_are_allowlisted() {
        let output = rewrite(
            "<a href=\"https://flora-s.net/x\">h</a>\
             <a href=\"mailto:hi@flora-s.net\">m</a>\
             <a href=\"tel:+100\">t</a>\
             <a href=\"#anchor\">a</a>\
             <a href=\"/rooted\">r</a>\
             <a href=\"javascript:alert(1)\">j</a>\
             <a href=\"data:text/html;base64,PHNjcmlwdD4=\">d</a>\
             <img src=\"data:image/png;base64,AAAA\" alt=\"i\">\
             <img src=\"https://media.flora-s.net/i.png\" alt=\"ok\">",
        );
        assert!(output.html.contains("https://flora-s.net/x"));
        assert!(output.html.contains("mailto:hi@flora-s.net"));
        assert!(output.html.contains("tel:+100"));
        assert!(output.html.contains("#anchor"));
        assert!(output.html.contains("/rooted"));
        assert!(output.html.contains("https://media.flora-s.net/i.png"));
        assert!(!output.html.contains("javascript:"));
        assert!(!output.html.contains("data:"));
        assert!(output.report.detects("javascript-url"));
        assert!(output.report.detects("data-url"));
    }

    #[test]
    fn encoded_and_whitespace_schemes_are_dropped() {
        for payload in [
            "<a href=\"&#106;avascript:alert(1)\">x</a>",
            "<a href=\"jav&#x09;ascript:alert(1)\">x</a>",
            "<a href=\"jav&#x0A;ascript:alert(1)\">x</a>",
            "<a href=\"JAVASCRIPT:alert(1)\">x</a>",
            "<a href=\" javascript:alert(1)\">x</a>",
            "<img src=\"&#x6a;avascript:alert(1)\">",
        ] {
            let output = rewrite(payload);
            assert!(
                !output.html.to_ascii_lowercase().contains("javascript"),
                "{payload} -> {}",
                output.html
            );
        }
    }

    #[test]
    fn mxss_corpus_never_produces_executable_markup() {
        for payload in [
            "<svg><p><style><img src=x onerror=alert(1)></style></p></svg>",
            "<math><mtext><table><mglyph><style><!--</style><img title=\"--&gt;&lt;img src=1 onerror=alert(1)&gt;\">",
            "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">",
            "<template><script>alert(1)</script></template>",
            "<form><math><mtext></form><form><mglyph><style></math><img src onerror=alert(1)>",
            "<svg><foreignObject><iframe srcdoc=\"<script>alert(1)</script>\"></iframe></foreignObject></svg>",
            "<div><b><i>misnested</b></i></div>",
            "<p>unclosed <span>span<div>div</span>",
        ] {
            let output = rewrite(payload);
            assert_no_executables(&output.html);
            verify_sanitized(&policy(), &output.html).expect("verified");
        }
    }

    #[test]
    fn forms_keep_allowlisted_fields_and_drop_the_rest() {
        let output = rewrite(
            "<form action=\"/gov/forms/statement\" method=\"post\" enctype=\"application/x-www-form-urlencoded\" target=\"_blank\">\
             <fieldset><legend>Statement</legend>\
             <label for=\"name\">Name</label>\
             <input type=\"text\" name=\"name\" id=\"name\" required placeholder=\"Full name\" formaction=\"/evil\">\
             <input type=\"hidden\" name=\"scope\" value=\"public\">\
             <select name=\"kind\"><option value=\"a\" selected>A</option></select>\
             <textarea name=\"body\" rows=\"4\" cols=\"40\"></textarea>\
             <button type=\"submit\" name=\"go\" value=\"1\">Send</button>\
             </fieldset></form>",
        );
        for expected in [
            "<form action=\"/gov/forms/statement\" method=\"post\"",
            "enctype=\"application/x-www-form-urlencoded\"",
            "<legend>Statement</legend>",
            "<label for=\"f-name\">Name</label>",
            "<input type=\"text\" name=\"name\" id=\"f-name\" required=\"\" placeholder=\"Full name\">",
            "<input type=\"hidden\" name=\"scope\" value=\"public\">",
            "<select name=\"kind\">",
            "<option value=\"a\" selected=\"\">A</option>",
            "<textarea name=\"body\" rows=\"4\" cols=\"40\"></textarea>",
            "<button type=\"submit\" name=\"go\" value=\"1\">Send</button>",
        ] {
            assert!(
                output.html.contains(expected),
                "missing {expected}: {}",
                output.html
            );
        }
        assert!(!output.html.contains("target="));
        assert!(!output.html.contains("formaction"));
    }

    #[test]
    fn external_links_get_noreferrer() {
        let output = rewrite("<a href=\"https://example.com/\">out</a>");
        assert_eq!(
            output.html,
            "<a href=\"https://example.com/\" rel=\"noreferrer\">out</a>"
        );
    }

    #[test]
    fn ids_are_prefixed_so_shell_ids_cannot_be_shadowed() {
        let output = rewrite("<div id=\"__flora_snapshot\">x</div>");
        assert!(output.html.contains("id=\"f-__flora_snapshot\""));
    }

    #[test]
    fn aria_attributes_survive_but_data_attributes_do_not() {
        let output = rewrite("<button aria-label=\"close\" data-action=\"delete\">x</button>");
        assert!(output.html.contains("aria-label=\"close\""));
        assert!(!output.html.contains("data-action"));
    }

    #[test]
    fn rewriter_fails_closed_on_oversize_and_encoding() {
        let policy = policy();
        let limits = RewriteLimits::with_max_input_bytes(8);
        assert!(matches!(
            rewrite_fragment("<p>0123456789</p>", &policy, limits),
            Err(RewriteError::TooLarge { limit: 8, .. })
        ));
        assert_eq!(
            rewrite_body(
                &[0xff, 0xfe],
                "text/html; charset=utf-8",
                &policy,
                RewriteLimits::default()
            ),
            Err(RewriteError::InvalidEncoding)
        );
        assert!(matches!(
            rewrite_body(b"{}", "application/json", &policy, RewriteLimits::default()),
            Err(RewriteError::UnsupportedContentType(_))
        ));
        assert_eq!(
            RewriteError::InvalidEncoding.status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn verification_rejects_a_weakened_policy_output() {
        let policy = policy();
        for (fragment, marker) in [
            ("<script>alert(1)</script>", "tag <script>"),
            ("<p onclick=\"x()\">t</p>", "inline handler"),
            ("<p style=\"color:red\">t</p>", "attribute style"),
            (
                "<a href=\"javascript:alert(1)\">x</a>",
                "uses scheme javascript",
            ),
            ("<a href=\" javascript:alert(1)\">x</a>", "whitespace"),
            (
                "<form action=\"javascript:alert(1)\"></form>",
                "uses scheme javascript",
            ),
            ("<div data-x=\"1\">t</div>", "attribute data-x"),
        ] {
            match verify_sanitized(&policy, fragment) {
                Err(RewriteError::ResidualExecutable(message)) => {
                    assert!(message.contains(marker), "{message} lacks {marker}");
                }
                other => panic!("{fragment} -> {other:?}"),
            }
        }
    }

    #[test]
    fn scanner_rejects_constructs_outside_the_serializer_subset() {
        for (fragment, expected) in [
            ("<p", ScanError::UnexpectedEnd),
            ("<!-- comment -->", ScanError::UnsupportedConstruct),
            ("<p class=unquoted>x</p>", ScanError::UnquotedAttribute),
            ("<p><b>x</p></b>", ScanError::MismatchedEndTag),
            ("<p>x", ScanError::UnclosedElement),
            ("<p>&#x27;</p>", ScanError::UnsupportedEntity),
            ("<P>x</P>", ScanError::UnsupportedConstruct),
        ] {
            assert_eq!(scan_elements(fragment), Err(expected), "{fragment}");
        }
        let elements =
            scan_elements("<div><p id=\"f-a\" title=\"a&amp;b\">x</p><br></div>").expect("scan");
        assert_eq!(elements.len(), 3);
        assert_eq!(elements[1].name, "p");
        assert_eq!(elements[1].depth, 1);
        assert_eq!(
            elements[1].attributes,
            vec![
                ("id".to_string(), "f-a".to_string()),
                ("title".to_string(), "a&b".to_string())
            ]
        );
    }

    #[test]
    fn content_type_essence_is_case_insensitive() {
        assert!(is_rewritable_content_type("text/html"));
        assert!(is_rewritable_content_type("Text/HTML; charset=utf-8"));
        assert!(!is_rewritable_content_type("application/xhtml+xml"));
        assert!(!is_rewritable_content_type("application/json"));
        assert!(!is_rewritable_content_type(""));
    }

    #[test]
    fn report_detects_dangerous_input() {
        let report = detect_constructs(
            "<SCRIPT>x</SCRIPT><img src=x onerror=alert(1)><a href=\"JavaScript:1\">x</a>",
        );
        assert!(report.contains("script"));
        assert!(report.contains("inline-handler"));
        assert!(report.contains("javascript-url"));
        let clean = detect_constructs("<p>plain</p>");
        assert!(clean.is_empty());
    }

    #[test]
    fn empty_input_is_an_empty_fragment() {
        let output = rewrite("");
        assert_eq!(output.html, "");
        assert_eq!(output.report.input_bytes, 0);
    }
}
