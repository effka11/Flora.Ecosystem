//! No-JS form flow — the shell-side contract (`web_upstream_trust.md` §1,
//! `form_token_contract_draft.md` §5, `stage2b_rust_ui.md` §3.12).
//!
//! Policy: **mitigate**. The shell declares every state-changing form as a
//! [`FormSchema`] and renders it with three hidden security fields: the form id,
//! the single-use form token and the session CSRF value. Hidden *data* fields
//! carry shell-owned values from the schema, and both render inspection and
//! submission require those values to match exactly — a compromised upstream
//! cannot retarget a mutation by editing a hidden input.
//!
//! On `POST` the shell validates origin, session CSRF, the token binding, the
//! exact field set and the shell honeypot before `flora-api` sees anything, then
//! answers `303` or re-renders with a fresh token. A compromised upstream that
//! adds or renames a field, swaps `action`, changes the method or injects a
//! hidden input is rejected with `403` at render inspection
//! ([`verify_rendered_forms`]) and again at submission
//! ([`verify_submission_request`]). `meta[http-equiv=refresh]`, `script` and
//! inline handlers never reach the browser because the rewriter drops them
//! ([`crate::upstream_html`]).
//!
//! P0-D11 adds the anonymous bot checks: the empty [`FORM_HONEYPOT_FIELD`] and
//! [`verify_submission_timing`], which rejects a submission faster than
//! [`DEFAULT_FORM_MIN_FILL_SECONDS`] after the token's `iat`. Both are
//! operational, not contract fields: `FormToken`, `RenderContext` and
//! `ClientCacheSnapshot` are unchanged.
//!
//! Page rendering, visible controls and asset wiring stay in P4-1b; this module
//! owns the contract, the statuses and the response shapes.

use std::collections::{BTreeMap, BTreeSet};

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use thiserror::Error;

use crate::csrf::{self, CsrfError};
use crate::form_token::VerifiedFormToken;
use crate::headers::is_same_origin_request;
use crate::policy::ShellPolicy;
use crate::upstream_html::{ScanError, ScannedElement, scan_elements};
use crate::upstream_response::{ResponseHeaderError, apply_rewritten_page_headers};

/// Hidden field carrying the single-use form token.
pub const FORM_TOKEN_FIELD: &str = "__flora_form_token";

/// Hidden field binding the rendered form to the shell schema.
pub const FORM_ID_FIELD: &str = "__flora_form_id";

/// Hidden field carrying the session CSRF value (no-JS transport).
pub const FORM_CSRF_FIELD: &str = "__flora_csrf";

/// Shell-owned honeypot field; it must be submitted empty (P0-D11).
pub const FORM_HONEYPOT_FIELD: &str = "__flora_website";

/// Default minimum time between `form_token.iat` and submission (P0-D11).
pub const DEFAULT_FORM_MIN_FILL_SECONDS: i64 = 3;

/// Only `POST` is a valid mutation method.
pub const FORM_METHOD_POST: &str = "post";

/// Only the urlencoded encoding is accepted.
pub const FORM_ENCTYPE: &str = "application/x-www-form-urlencoded";

/// `303` after a successful no-JS mutation.
pub const POST_REDIRECT_STATUS: StatusCode = StatusCode::SEE_OTHER;

/// Kind of a declared form field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormFieldKind {
    /// `input[type=text]`.
    Text,
    /// `input[type=email]`.
    Email,
    /// `input[type=number]`.
    Number,
    /// `input[type=date]`.
    Date,
    /// `input[type=checkbox]`.
    Checkbox,
    /// `input[type=radio]`.
    Radio,
    /// `select`.
    Select,
    /// `textarea`.
    TextArea,
    /// `input[type=hidden]` declared by the shell schema.
    Hidden,
}

impl FormFieldKind {
    /// `input` type for this kind; `None` for `select`/`textarea`.
    #[must_use]
    pub const fn input_type(self) -> Option<&'static str> {
        Some(match self {
            Self::Text => "text",
            Self::Email => "email",
            Self::Number => "number",
            Self::Date => "date",
            Self::Checkbox => "checkbox",
            Self::Radio => "radio",
            Self::Hidden => "hidden",
            Self::Select | Self::TextArea => return None,
        })
    }

    /// Tag that renders this kind.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::TextArea => "textarea",
            _ => "input",
        }
    }

    /// Kind of an `input` element; `None` for types the shell does not accept.
    #[must_use]
    pub fn from_input_type(input_type: &str) -> Option<Self> {
        match input_type {
            "" | "text" => Some(Self::Text),
            "email" => Some(Self::Email),
            "number" => Some(Self::Number),
            "date" => Some(Self::Date),
            "checkbox" => Some(Self::Checkbox),
            "radio" => Some(Self::Radio),
            "hidden" => Some(Self::Hidden),
            _ => None,
        }
    }
}

/// One declared field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormFieldSpec {
    /// Submitted name.
    pub name: String,
    /// Expected control kind.
    pub kind: FormFieldKind,
    /// Whether the field must be present in the submission.
    pub required: bool,
    /// Shell-owned value of a hidden field; `None` for interactive fields.
    pub value: Option<String>,
}

impl FormFieldSpec {
    /// Declares an interactive field.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: FormFieldKind, required: bool) -> Self {
        Self {
            name: name.into(),
            kind,
            required,
            value: None,
        }
    }

    /// Declares a hidden field with a shell-owned value.
    #[must_use]
    pub fn hidden(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: FormFieldKind::Hidden,
            required: true,
            value: Some(value.into()),
        }
    }
}

/// Shell-owned description of one state-changing form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormSchema {
    /// Stable form id rendered into [`FORM_ID_FIELD`].
    pub form_id: String,
    /// Route scope the form belongs to.
    pub route_scope: String,
    /// Rooted same-origin action path.
    pub action: String,
    /// Declared fields; the submitted set must match exactly.
    pub fields: Vec<FormFieldSpec>,
}

impl FormSchema {
    /// Declares a form.
    #[must_use]
    pub fn new(
        form_id: impl Into<String>,
        route_scope: impl Into<String>,
        action: impl Into<String>,
        fields: Vec<FormFieldSpec>,
    ) -> Self {
        Self {
            form_id: form_id.into(),
            route_scope: route_scope.into(),
            action: action.into(),
            fields,
        }
    }

    /// Validates the declaration before it is rendered or used for verification.
    ///
    /// # Errors
    ///
    /// Returns [`FormSchemaError`] for empty ids, a non-rooted action, a reserved
    /// or malformed field name, a duplicate field or a hidden field without a
    /// value.
    pub fn validate(&self) -> Result<(), FormSchemaError> {
        for (name, value) in [
            ("form_id", self.form_id.as_str()),
            ("route_scope", self.route_scope.as_str()),
            ("action", self.action.as_str()),
        ] {
            if value.is_empty() {
                return Err(FormSchemaError::EmptyField(name));
            }
        }
        if !is_rooted_action(&self.action) {
            return Err(FormSchemaError::InvalidAction(self.action.clone()));
        }
        let mut seen = BTreeSet::new();
        for field in &self.fields {
            if field.name.is_empty() {
                return Err(FormSchemaError::EmptyField("field name"));
            }
            if !field
                .name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
            {
                return Err(FormSchemaError::InvalidFieldName(field.name.clone()));
            }
            if is_reserved_field(&field.name) {
                return Err(FormSchemaError::ReservedField(field.name.clone()));
            }
            if !seen.insert(field.name.as_str()) {
                return Err(FormSchemaError::DuplicateField(field.name.clone()));
            }
            if let (FormFieldKind::Hidden, None | Some("")) = (field.kind, field.value.as_deref()) {
                return Err(FormSchemaError::HiddenFieldWithoutValue(field.name.clone()));
            }
        }
        Ok(())
    }

    /// Declared field by submitted name.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&FormFieldSpec> {
        self.fields.iter().find(|field| field.name == name)
    }
}

fn is_rooted_action(action: &str) -> bool {
    action.starts_with('/')
        && !action.starts_with("//")
        && !action.contains('\\')
        && !action
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        && !action.contains(['?', '#'])
        && !action.split('/').any(|segment| segment == "..")
}

fn is_reserved_field(name: &str) -> bool {
    matches!(
        name,
        FORM_TOKEN_FIELD | FORM_ID_FIELD | FORM_CSRF_FIELD | FORM_HONEYPOT_FIELD
    ) || name.starts_with("__flora_")
}

/// Invalid shell form declaration. A schema bug is a server error, never a
/// user-facing `403`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormSchemaError {
    /// A required declaration value is empty.
    #[error("{0} must not be empty")]
    EmptyField(&'static str),
    /// The action is not a rooted same-origin path.
    #[error("form action {0:?} must be a rooted path")]
    InvalidAction(String),
    /// The field name is not a plain identifier.
    #[error("form field name {0:?} is not allowed")]
    InvalidFieldName(String),
    /// The field name collides with a shell security field.
    #[error("form field name {0:?} is reserved")]
    ReservedField(String),
    /// The field name is declared twice.
    #[error("form field {0:?} is declared twice")]
    DuplicateField(String),
    /// A hidden field has no shell-owned value.
    #[error("hidden form field {0:?} needs a value")]
    HiddenFieldWithoutValue(String),
}

impl FormSchemaError {
    /// HTTP status: a broken declaration is a server error.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

/// Rendering failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormRenderError {
    /// The schema is invalid.
    #[error(transparent)]
    Schema(#[from] FormSchemaError),
    /// A security field value is missing.
    #[error("{0} must not be empty")]
    EmptyValue(&'static str),
}

impl FormRenderError {
    /// HTTP status.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

/// Renders the `<form>` open tag, the three hidden security fields and the
/// empty honeypot field.
///
/// The visible controls are the shell renderer's job; this prelude is what the
/// submission contract checks.
///
/// # Errors
///
/// Returns [`FormRenderError`] for an invalid schema or an empty token value.
pub fn render_form_prelude(
    schema: &FormSchema,
    form_token: &str,
    csrf_token: &str,
) -> Result<String, FormRenderError> {
    schema.validate()?;
    if form_token.is_empty() {
        return Err(FormRenderError::EmptyValue(FORM_TOKEN_FIELD));
    }
    if csrf_token.is_empty() {
        return Err(FormRenderError::EmptyValue(FORM_CSRF_FIELD));
    }
    let mut html = format!(
        "<form method=\"{FORM_METHOD_POST}\" action=\"{}\" enctype=\"{FORM_ENCTYPE}\">",
        escape_attribute(&schema.action)
    );
    for (name, value) in [
        (FORM_ID_FIELD, schema.form_id.as_str()),
        (FORM_TOKEN_FIELD, form_token),
        (FORM_CSRF_FIELD, csrf_token),
    ] {
        html.push_str(&format!(
            "<input type=\"hidden\" name=\"{name}\" value=\"{}\">",
            escape_attribute(value)
        ));
    }
    html.push_str(&format!(
        "<input type=\"hidden\" name=\"{FORM_HONEYPOT_FIELD}\" value=\"\">"
    ));
    for field in &schema.fields {
        if let (FormFieldKind::Hidden, Some(value)) = (field.kind, field.value.as_deref()) {
            html.push_str(&format!(
                "<input type=\"hidden\" name=\"{}\" value=\"{}\">",
                escape_attribute(&field.name),
                escape_attribute(value)
            ));
        }
    }
    Ok(html)
}

fn escape_attribute(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\u{a0}' => escaped.push_str("&nbsp;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Verified submission values for the fields the schema declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedSubmission {
    /// Declared fields in name order; security fields are never included.
    pub fields: BTreeMap<String, String>,
}

/// Rejected form request. Everything except an unparseable body is `403`: the
/// client must render a fresh form.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormRejection {
    /// Declared schema is invalid (server bug).
    #[error(transparent)]
    Schema(#[from] FormSchemaError),
    /// The request is a cross-origin mutation.
    #[error("cross-origin form submission")]
    CrossOrigin,
    /// The session CSRF transport failed.
    #[error("session csrf: {0}")]
    Csrf(#[from] CsrfError),
    /// The body is not valid urlencoded form data.
    #[error("form body is not valid application/x-www-form-urlencoded")]
    MalformedBody,
    /// The form id field disagrees with the token.
    #[error("form id {0:?} does not match the rendered form")]
    FormIdMismatch(String),
    /// The token belongs to another form or route.
    #[error("form token binding mismatch: {0}")]
    TokenBinding(&'static str),
    /// A submitted field is not declared.
    #[error("field {0:?} is not part of the rendered form")]
    UnknownField(String),
    /// A field was submitted twice.
    #[error("field {0:?} was submitted twice")]
    DuplicateField(String),
    /// A declared required field is missing.
    #[error("field {0:?} is required")]
    MissingField(String),
    /// A hidden field value differs from the shell-owned value.
    #[error("hidden field {0:?} does not carry the shell value")]
    FieldValueMismatch(String),
    /// A security hidden field is missing from the rendered form.
    #[error("security field {0} is missing")]
    MissingSecurityField(&'static str),
    /// The honeypot field was filled in.
    #[error("form honeypot was filled")]
    Honeypot,
    /// The form was submitted faster than the minimum fill time.
    #[error("form was submitted too quickly")]
    TooFast,
    /// The rendered form does not carry a form id.
    #[error("rendered form for action {0:?} carries no form id")]
    MissingFormId(String),
    /// The rendered form id has no shell schema on this route.
    #[error("rendered form {0:?} has no shell schema")]
    UnboundForm(String),
    /// The rendered action differs from the schema.
    #[error("rendered action {actual:?} does not match {expected:?}")]
    ActionMismatch {
        /// Schema action.
        expected: String,
        /// Rendered action.
        actual: String,
    },
    /// The form does not submit with `POST`.
    #[error("rendered form method {0:?} is not post")]
    MethodNotPost(String),
    /// The form uses an unsupported encoding.
    #[error("form encoding {0:?} is not supported")]
    EnctypeUnsupported(String),
    /// The control kind differs from the schema.
    #[error("field {name:?} is {observed:?}, schema declares {expected:?}")]
    FieldKindMismatch {
        /// Field name.
        name: String,
        /// Declared kind.
        expected: FormFieldKind,
        /// Rendered kind.
        observed: FormFieldKind,
    },
    /// A control the shell does not accept (`file`, `password`, named buttons).
    #[error("field {0:?} uses an unsupported control")]
    UnsupportedField(String),
    /// The same field name appears twice in the rendered form.
    #[error("field {0:?} is rendered twice")]
    DuplicateRenderedField(String),
}

impl FormRejection {
    /// HTTP status for the rejection.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        match self {
            Self::MalformedBody => StatusCode::BAD_REQUEST,
            Self::Schema(error) => error.status(),
            _ => StatusCode::FORBIDDEN,
        }
    }

    /// Message shown to the client; never echoes attacker-controlled text.
    #[must_use]
    pub const fn public_message(&self) -> &'static str {
        match self {
            Self::Schema(_) => "form rendering failed",
            Self::MalformedBody => "form submission is malformed",
            Self::CrossOrigin => "cross-origin form submission is not allowed",
            Self::Csrf(_) => "form submission failed the session check",
            _ => "form submission does not match the rendered form",
        }
    }
}

/// Validates one no-JS submission: origin, session CSRF, token binding, the exact
/// field set and the shell-owned values of hidden fields.
///
/// # Errors
///
/// Returns [`FormRejection`]; an unparseable body is `400`, every contract
/// violation is `403`.
pub fn verify_submission_request(
    policy: &ShellPolicy,
    schema: &FormSchema,
    token: &VerifiedFormToken,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<VerifiedSubmission, FormRejection> {
    schema.validate()?;
    if !is_same_origin_request(policy, headers) {
        return Err(FormRejection::CrossOrigin);
    }
    let pairs = parse_urlencoded(body)?;
    let mut submitted_csrf = None;
    let mut submitted_form_id = None;
    let mut submitted_token = false;
    let mut submitted_honeypot = false;
    let mut declared = Vec::new();
    for (name, value) in pairs {
        match name.as_str() {
            FORM_CSRF_FIELD => {
                if submitted_csrf.replace(value).is_some() {
                    return Err(FormRejection::DuplicateField(FORM_CSRF_FIELD.to_string()));
                }
            }
            FORM_HONEYPOT_FIELD => {
                if std::mem::replace(&mut submitted_honeypot, true) {
                    return Err(FormRejection::DuplicateField(
                        FORM_HONEYPOT_FIELD.to_string(),
                    ));
                }
                if !value.is_empty() {
                    return Err(FormRejection::Honeypot);
                }
            }
            FORM_ID_FIELD => {
                if submitted_form_id.replace(value).is_some() {
                    return Err(FormRejection::DuplicateField(FORM_ID_FIELD.to_string()));
                }
            }
            FORM_TOKEN_FIELD => {
                if std::mem::replace(&mut submitted_token, true) {
                    return Err(FormRejection::DuplicateField(FORM_TOKEN_FIELD.to_string()));
                }
            }
            _ => declared.push((name, value)),
        }
    }
    csrf::verify_form_field(policy, headers, submitted_csrf.as_deref())?;
    if token.form_id != schema.form_id || token.route_scope != schema.route_scope {
        return Err(FormRejection::TokenBinding("form/route mismatch"));
    }
    if let Some(form_id) = submitted_form_id
        && form_id != schema.form_id
    {
        return Err(FormRejection::FormIdMismatch(form_id));
    }
    let fields = verify_field_set(schema, declared)?;
    Ok(VerifiedSubmission { fields })
}

fn verify_field_set(
    schema: &FormSchema,
    submitted: Vec<(String, String)>,
) -> Result<BTreeMap<String, String>, FormRejection> {
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in submitted {
        let Some(spec) = schema.field(&name) else {
            return Err(FormRejection::UnknownField(name));
        };
        if spec.kind == FormFieldKind::Hidden && spec.value.as_deref() != Some(value.as_str()) {
            return Err(FormRejection::FieldValueMismatch(name));
        }
        if fields.insert(name.clone(), value).is_some() {
            return Err(FormRejection::DuplicateField(name));
        }
    }
    for field in &schema.fields {
        if field.required && !fields.contains_key(&field.name) {
            return Err(FormRejection::MissingField(field.name.clone()));
        }
    }
    Ok(fields)
}

/// Enforces the minimum fill time from the signed `form_token.iat` (P0-D11).
///
/// A non-positive `min_fill_seconds` disables the check. A token issued in the
/// future within the accepted clock skew is still treated as too fast because
/// the elapsed time is negative.
///
/// # Errors
///
/// Returns [`FormRejection::TooFast`] (`403`) when the submission arrives too
/// soon after issue.
pub fn verify_submission_timing(
    token: &VerifiedFormToken,
    now: i64,
    min_fill_seconds: i64,
) -> Result<(), FormRejection> {
    if min_fill_seconds <= 0 {
        return Ok(());
    }
    if now.saturating_sub(token.iat) < min_fill_seconds {
        return Err(FormRejection::TooFast);
    }
    Ok(())
}

/// Reads one submitted field without verifying the form contract.
///
/// Used to locate the single-use token before the schema is known (the token
/// binding selects it). Duplicates are left to [`verify_submission_request`],
/// which is the authority on the field set.
///
/// # Errors
///
/// Returns [`FormRejection::MalformedBody`] for a body that is not valid
/// urlencoded data.
pub fn submitted_field(body: &[u8], name: &str) -> Result<Option<String>, FormRejection> {
    let pairs = parse_urlencoded(body)?;
    Ok(pairs
        .into_iter()
        .find_map(|(field, value)| (field == name).then_some(value)))
}

/// Strict `application/x-www-form-urlencoded` parser.
fn parse_urlencoded(body: &[u8]) -> Result<Vec<(String, String)>, FormRejection> {
    let body = std::str::from_utf8(body).map_err(|_| FormRejection::MalformedBody)?;
    if body.is_empty() {
        return Ok(Vec::new());
    }
    let mut pairs = Vec::new();
    for segment in body.split('&') {
        if segment.is_empty() {
            return Err(FormRejection::MalformedBody);
        }
        let (name, value) = match segment.split_once('=') {
            Some((name, value)) => (name, value),
            None => (segment, ""),
        };
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if name.is_empty() || name.contains('\0') || value.contains('\0') {
            return Err(FormRejection::MalformedBody);
        }
        pairs.push((name, value));
    }
    Ok(pairs)
}

fn percent_decode(raw: &str) -> Result<String, FormRejection> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .copied()
                    .ok_or(FormRejection::MalformedBody)?;
                let low = bytes
                    .get(index + 2)
                    .copied()
                    .ok_or(FormRejection::MalformedBody)?;
                let high = (high as char)
                    .to_digit(16)
                    .ok_or(FormRejection::MalformedBody)?;
                let low = (low as char)
                    .to_digit(16)
                    .ok_or(FormRejection::MalformedBody)?;
                decoded.push(((high * 16 + low) & 0xff) as u8);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| FormRejection::MalformedBody)
}

/// One rendered control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedField {
    /// Control name.
    pub name: String,
    /// Control kind.
    pub kind: FormFieldKind,
    /// `value` attribute when the serializer kept one.
    pub value: Option<String>,
}

/// One rendered form, as the browser will submit it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedForm {
    /// `action` attribute (`""` when absent).
    pub action: String,
    /// `method` attribute, lowercased (`""` when absent, i.e. GET).
    pub method: String,
    /// `enctype` attribute when present.
    pub enctype: Option<String>,
    /// Named controls that carry data.
    pub fields: Vec<RenderedField>,
}

impl RenderedForm {
    fn field(&self, name: &str) -> Option<&RenderedField> {
        self.fields.iter().find(|field| field.name == name)
    }
}

/// Form inspection failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormInspectionError {
    /// The fragment is not readable as the serializer's subset.
    #[error("form inspection: {0}")]
    Unreadable(#[from] ScanError),
    /// The form uses a control the shell does not accept.
    #[error("form uses unsupported control {0:?}")]
    UnsupportedControl(String),
}

/// Extracts every rendered form from sanitized content.
///
/// # Errors
///
/// Returns [`FormInspectionError::Unreadable`] when the fragment is outside the
/// serializer's subset or uses a control the shell does not accept.
pub fn observe_forms(fragment: &str) -> Result<Vec<RenderedForm>, FormInspectionError> {
    let elements = scan_elements(fragment)?;
    let mut forms: Vec<RenderedForm> = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    for element in elements {
        if let Some((_, depth)) = open
            && element.depth <= depth
        {
            open = None;
        }
        if element.name == "form" {
            let action = attribute(&element.attributes, "action")
                .unwrap_or_default()
                .to_string();
            let method = attribute(&element.attributes, "method")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let enctype = attribute(&element.attributes, "enctype").map(str::to_string);
            forms.push(RenderedForm {
                action,
                method,
                enctype,
                fields: Vec::new(),
            });
            open = Some((forms.len() - 1, element.depth));
            continue;
        }
        let Some((index, _)) = open else { continue };
        if let Some(field) = rendered_field(&element)? {
            forms[index].fields.push(field);
        }
    }
    Ok(forms)
}

fn rendered_field(element: &ScannedElement) -> Result<Option<RenderedField>, FormInspectionError> {
    let Some(name) = attribute(&element.attributes, "name") else {
        return Ok(None);
    };
    let kind = match element.name.as_str() {
        "select" => FormFieldKind::Select,
        "textarea" => FormFieldKind::TextArea,
        "input" => {
            let input_type = attribute(&element.attributes, "type")
                .unwrap_or("text")
                .to_ascii_lowercase();
            match input_type.as_str() {
                "submit" | "reset" | "button" | "image" => {
                    return Err(FormInspectionError::UnsupportedControl(
                        input_type.to_string(),
                    ));
                }
                other => match FormFieldKind::from_input_type(other) {
                    Some(kind) => kind,
                    None => {
                        return Err(FormInspectionError::UnsupportedControl(
                            input_type.to_string(),
                        ));
                    }
                },
            }
        }
        "button" => {
            return Err(FormInspectionError::UnsupportedControl(
                "button".to_string(),
            ));
        }
        _ => return Ok(None),
    };
    Ok(Some(RenderedField {
        name: name.to_string(),
        kind,
        value: attribute(&element.attributes, "value").map(str::to_string),
    }))
}

fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(attribute, _)| attribute == name)
        .map(|(_, value)| value.as_str())
}

/// Checks that every rendered form on `route_scope` matches a shell schema.
///
/// # Errors
///
/// Returns [`FormRejection`] for an unbound form, a wrong action/method/encoding,
/// a missing security field, a hidden value that is not the shell's, or any
/// field-set deviation.
pub fn verify_rendered_forms(
    route_scope: &str,
    forms: &[RenderedForm],
    schemas: &[FormSchema],
) -> Result<(), FormRejection> {
    for form in forms {
        if form.method != FORM_METHOD_POST {
            return Err(FormRejection::MethodNotPost(form.method.clone()));
        }
        if let Some(enctype) = form.enctype.as_deref() {
            let essence = enctype
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if essence != FORM_ENCTYPE {
                return Err(FormRejection::EnctypeUnsupported(enctype.to_string()));
            }
        }
        let form_id = form
            .field(FORM_ID_FIELD)
            .filter(|field| field.kind == FormFieldKind::Hidden)
            .and_then(|field| field.value.as_deref())
            .ok_or_else(|| FormRejection::MissingFormId(form.action.clone()))?;
        let schema = schemas
            .iter()
            .find(|schema| schema.route_scope == route_scope && schema.form_id == form_id)
            .ok_or_else(|| FormRejection::UnboundForm(form_id.to_string()))?;
        schema.validate()?;
        if form.action != schema.action {
            return Err(FormRejection::ActionMismatch {
                expected: schema.action.clone(),
                actual: form.action.clone(),
            });
        }
        for security in [FORM_TOKEN_FIELD, FORM_CSRF_FIELD] {
            if form
                .field(security)
                .filter(|field| field.kind == FormFieldKind::Hidden)
                .is_none()
            {
                return Err(FormRejection::MissingSecurityField(security));
            }
        }
        let mut seen = BTreeSet::new();
        for field in &form.fields {
            if is_reserved_field(&field.name) {
                continue;
            }
            if !seen.insert(field.name.as_str()) {
                return Err(FormRejection::DuplicateRenderedField(field.name.clone()));
            }
            let Some(spec) = schema.field(&field.name) else {
                return Err(FormRejection::UnknownField(field.name.clone()));
            };
            if spec.kind != field.kind {
                return Err(FormRejection::FieldKindMismatch {
                    name: field.name.clone(),
                    expected: spec.kind,
                    observed: field.kind,
                });
            }
            if spec.kind == FormFieldKind::Hidden
                && spec.value.as_deref() != Some(field.value.as_deref().unwrap_or_default())
            {
                return Err(FormRejection::FieldValueMismatch(field.name.clone()));
            }
        }
        for spec in &schema.fields {
            if !seen.contains(spec.name.as_str()) {
                return Err(FormRejection::MissingField(spec.name.clone()));
            }
        }
    }
    Ok(())
}

/// Flow failure: an invalid redirect target or a header build error. Both are
/// server errors, never a user-facing rejection.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormFlowError {
    /// The redirect target is outside the shell origin.
    #[error("post-submit redirect {0:?} is not allowed")]
    InvalidRedirect(String),
    /// Redirect allowlist configuration failed.
    #[error(transparent)]
    Headers(#[from] ResponseHeaderError),
    /// Page headers could not be built (nonce).
    #[error(transparent)]
    Csp(#[from] crate::csp::CspError),
}

impl FormFlowError {
    /// HTTP status.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

/// `303` to `location` after a successful mutation.
///
/// # Errors
///
/// Returns [`FormFlowError`] when the location is not a same-origin reference or
/// the allowlist cannot be built.
pub fn redirect_after_post(
    policy: &ShellPolicy,
    location: &str,
) -> Result<Response, FormFlowError> {
    let allowlist = crate::upstream_response::RedirectAllowlist::new(&policy.public_origin)?;
    if !allowlist.permits(location) {
        return Err(FormFlowError::InvalidRedirect(location.to_string()));
    }
    let mut response = Response::new(Body::empty());
    *response.status_mut() = POST_REDIRECT_STATUS;
    let headers = response.headers_mut();
    headers.insert(
        http::header::LOCATION,
        HeaderValue::from_str(location)
            .map_err(|_| FormFlowError::InvalidRedirect(location.to_string()))?,
    );
    headers.insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    headers.insert(http::header::VARY, HeaderValue::from_static("Cookie"));
    headers.insert(
        http::header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

/// Re-renders the form with validation errors and a fresh token.
///
/// # Errors
///
/// Returns [`FormFlowError`] when the page headers cannot be built.
pub fn rerender_form(
    policy: &ShellPolicy,
    nonce: &str,
    body: &str,
) -> Result<Response, FormFlowError> {
    let mut response = Response::new(Body::from(body.to_string()));
    *response.status_mut() = StatusCode::OK;
    apply_rewritten_page_headers(response.headers_mut(), policy, nonce)?;
    Ok(response)
}

/// Rejection response: static message, `no-store`, `nosniff`.
#[must_use]
pub fn rejection_response(rejection: &FormRejection) -> Response {
    let mut response = Response::new(Body::from(format!("{}\n", rejection.public_message())));
    *response.status_mut() = rejection.status();
    let headers = response.headers_mut();
    headers.insert(
        http::header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    headers.insert(
        http::header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form_token::{FORM_TOKEN_GOV_TTL_SECONDS, FormTokenBinding, issue_form_token};
    use crate::token_ring::KeyRing;
    use crate::upstream_html::{RewriteLimits, UpstreamHtmlPolicy, rewrite_fragment};
    use ed25519_dalek::SigningKey;
    use http::header::HeaderName;

    const NONCE: &str = "0123456789abcdef";

    fn ring() -> KeyRing {
        KeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring")
    }

    fn schema() -> FormSchema {
        FormSchema::new(
            "statement-request",
            "gov/forms/statement",
            "/gov/forms/statement",
            vec![
                FormFieldSpec::new("name", FormFieldKind::Text, true),
                FormFieldSpec::new("kind", FormFieldKind::Select, true),
                FormFieldSpec::new("body", FormFieldKind::TextArea, false),
                FormFieldSpec::hidden("scope", "public"),
            ],
        )
    }

    fn binding() -> FormTokenBinding {
        FormTokenBinding {
            form_id: "statement-request".to_string(),
            route_scope: "gov/forms/statement".to_string(),
            origin: "https://gov.flora-s.net".to_string(),
            session_id: Some("sess-1".to_string()),
            account_id: Some("acct-1".to_string()),
        }
    }

    fn policy() -> ShellPolicy {
        ShellPolicy::gov()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::ORIGIN,
            HeaderValue::from_static("https://gov.flora-s.net"),
        );
        headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        headers.insert(
            http::header::COOKIE,
            HeaderValue::from_static("__Host-flora_csrf=csrf-value"),
        );
        headers.insert(
            HeaderName::from_static("x-flora-csrf"),
            HeaderValue::from_static("csrf-value"),
        );
        headers
    }

    fn verified_token(now: i64) -> VerifiedFormToken {
        let (value, _) = issue_form_token(
            &ring(),
            &crate::form_token::FormTokenRequest {
                binding: binding(),
                ttl_seconds: FORM_TOKEN_GOV_TTL_SECONDS,
            },
            now,
        )
        .expect("token");
        crate::form_token::verify_form_token(&ring(), &value, now + 1, &binding())
            .expect("verified")
    }

    fn rendered_form(action: &str, extra: &str) -> String {
        format!(
            "<form method=\"post\" action=\"{action}\" enctype=\"application/x-www-form-urlencoded\">\
             <input type=\"hidden\" name=\"{FORM_ID_FIELD}\" value=\"statement-request\">\
             <input type=\"hidden\" name=\"{FORM_TOKEN_FIELD}\" value=\"f1.kid.payload.sig\">\
             <input type=\"hidden\" name=\"{FORM_CSRF_FIELD}\" value=\"csrf-value\">\
             <input type=\"hidden\" name=\"{FORM_HONEYPOT_FIELD}\" value=\"\">\
             <label for=\"f-name\">Name</label>\
             <input type=\"text\" name=\"name\" id=\"f-name\" required=\"\">\
             <select name=\"kind\"><option value=\"a\">A</option></select>\
             <textarea name=\"body\"></textarea>\
             <input type=\"hidden\" name=\"scope\" value=\"public\">{extra}</form>"
        )
    }

    #[test]
    fn schema_validation_catches_declaration_bugs() {
        assert_eq!(schema().validate(), Ok(()));
        for (broken, expected) in [
            (
                FormSchema::new("", "r", "/a", Vec::new()),
                FormSchemaError::EmptyField("form_id"),
            ),
            (
                FormSchema::new("f", "r", "a", Vec::new()),
                FormSchemaError::InvalidAction("a".to_string()),
            ),
            (
                FormSchema::new("f", "r", "/a/../b", Vec::new()),
                FormSchemaError::InvalidAction("/a/../b".to_string()),
            ),
            (
                FormSchema::new(
                    "f",
                    "r",
                    "/a",
                    vec![
                        FormFieldSpec::new("x", FormFieldKind::Text, false),
                        FormFieldSpec::new("x", FormFieldKind::Text, false),
                    ],
                ),
                FormSchemaError::DuplicateField("x".to_string()),
            ),
            (
                FormSchema::new(
                    "f",
                    "r",
                    "/a",
                    vec![FormFieldSpec::new("bad name", FormFieldKind::Text, false)],
                ),
                FormSchemaError::InvalidFieldName("bad name".to_string()),
            ),
            (
                FormSchema::new(
                    "f",
                    "r",
                    "/a",
                    vec![FormFieldSpec::new("__flora_x", FormFieldKind::Text, false)],
                ),
                FormSchemaError::ReservedField("__flora_x".to_string()),
            ),
            (
                FormSchema::new(
                    "f",
                    "r",
                    "/a",
                    vec![FormFieldSpec {
                        name: "x".to_string(),
                        kind: FormFieldKind::Hidden,
                        required: true,
                        value: None,
                    }],
                ),
                FormSchemaError::HiddenFieldWithoutValue("x".to_string()),
            ),
        ] {
            assert_eq!(broken.validate(), Err(expected));
        }
        assert_eq!(
            FormSchemaError::EmptyField("form_id").status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[test]
    fn prelude_renders_the_three_security_fields() {
        let html =
            render_form_prelude(&schema(), "f1.kid.payload.sig", "csrf-value").expect("prelude");
        assert!(html.starts_with("<form method=\"post\" action=\"/gov/forms/statement\""));
        assert!(html.contains("enctype=\"application/x-www-form-urlencoded\""));
        assert!(html.contains(&format!(
            "<input type=\"hidden\" name=\"{FORM_ID_FIELD}\" value=\"statement-request\">"
        )));
        assert!(html.contains(&format!(
            "<input type=\"hidden\" name=\"{FORM_TOKEN_FIELD}\" value=\"f1.kid.payload.sig\">"
        )));
        assert!(html.contains(&format!(
            "<input type=\"hidden\" name=\"{FORM_CSRF_FIELD}\" value=\"csrf-value\">"
        )));
        assert!(
            html.contains(&format!(
                "<input type=\"hidden\" name=\"{FORM_HONEYPOT_FIELD}\" value=\"\">"
            )),
            "the prelude must render the empty honeypot: {html}"
        );
        assert!(
            html.contains("<input type=\"hidden\" name=\"scope\" value=\"public\">"),
            "declared hidden fields must be rendered by the prelude: {html}"
        );
        assert!(matches!(
            render_form_prelude(&schema(), "", "csrf"),
            Err(FormRenderError::EmptyValue(_))
        ));
        let mut escaped = schema();
        escaped.action = "/a".to_string();
        assert!(
            render_form_prelude(&escaped, "f1.x.y.z", "c")
                .expect("prelude")
                .contains("action=\"/a\"")
        );
    }

    #[test]
    fn submission_happy_path_returns_declared_values() {
        let token = verified_token(1_000);
        let body = b"name=Ada&kind=a&body=Hello+world&scope=public\
            &__flora_form_id=statement-request&__flora_csrf=csrf-value&__flora_website=";
        let submission = verify_submission_request(&policy(), &schema(), &token, &headers(), body)
            .expect("submission");
        assert_eq!(
            submission.fields.get("name").map(String::as_str),
            Some("Ada")
        );
        assert_eq!(
            submission.fields.get("body").map(String::as_str),
            Some("Hello world")
        );
        assert!(!submission.fields.contains_key(FORM_CSRF_FIELD));
        assert!(!submission.fields.contains_key(FORM_ID_FIELD));
    }

    #[test]
    fn honeypot_and_min_fill_time_reject_bots() {
        let token = verified_token(1_000);
        let bot = b"name=Ada&kind=a&scope=public&__flora_csrf=csrf-value&__flora_website=https://spam.example";
        let rejection = verify_submission_request(&policy(), &schema(), &token, &headers(), bot)
            .expect_err("bot");
        assert_eq!(rejection, FormRejection::Honeypot);
        assert_eq!(rejection.status(), StatusCode::FORBIDDEN);
        let duplicate = b"name=Ada&kind=a&scope=public&__flora_csrf=csrf-value&__flora_website=&__flora_website=";
        assert_eq!(
            verify_submission_request(&policy(), &schema(), &token, &headers(), duplicate)
                .expect_err("duplicate"),
            FormRejection::DuplicateField(FORM_HONEYPOT_FIELD.to_string())
        );

        assert_eq!(
            verify_submission_timing(&token, 1_000, DEFAULT_FORM_MIN_FILL_SECONDS),
            Err(FormRejection::TooFast)
        );
        assert_eq!(
            verify_submission_timing(&token, 1_002, DEFAULT_FORM_MIN_FILL_SECONDS),
            Err(FormRejection::TooFast)
        );
        assert_eq!(
            verify_submission_timing(&token, 1_003, DEFAULT_FORM_MIN_FILL_SECONDS),
            Ok(())
        );
        assert_eq!(
            verify_submission_timing(&token, 900, DEFAULT_FORM_MIN_FILL_SECONDS),
            Err(FormRejection::TooFast),
            "a token issued in the future within the clock skew is still too fast"
        );
        assert_eq!(verify_submission_timing(&token, 1_000, 0), Ok(()));
        assert_eq!(FormRejection::TooFast.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn submission_rejects_unknown_duplicate_missing_and_hidden_mutation() {
        let token = verified_token(1_000);
        let header = headers();
        for (body, expected) in [
            (
                &b"name=Ada&kind=a&body=x&scope=public&evil=1&__flora_csrf=csrf-value"[..],
                FormRejection::UnknownField("evil".to_string()),
            ),
            (
                &b"name=Ada&name=Bob&kind=a&body=x&scope=public&__flora_csrf=csrf-value"[..],
                FormRejection::DuplicateField("name".to_string()),
            ),
            (
                &b"kind=a&body=x&scope=public&__flora_csrf=csrf-value"[..],
                FormRejection::MissingField("name".to_string()),
            ),
            (
                &b"name=Ada&kind=a&body=x&scope=admin&__flora_csrf=csrf-value"[..],
                FormRejection::FieldValueMismatch("scope".to_string()),
            ),
            (
                &b"name=Ada&kind=a&body=x&scope=public&__flora_form_id=other&__flora_csrf=csrf-value"[..],
                FormRejection::FormIdMismatch("other".to_string()),
            ),
            (
                &b"name=Ada&kind=a&body=x&scope=public&__flora_csrf=wrong"[..],
                FormRejection::Csrf(CsrfError::Mismatch),
            ),
            (
                &b"name=Ada&kind=a&body=x&scope=public&__flora_csrf=csrf-value&%zz=1"[..],
                FormRejection::MalformedBody,
            ),
            (
                &b"name=Ada&&kind=a&scope=public&__flora_csrf=csrf-value"[..],
                FormRejection::MalformedBody,
            ),
            (
                &b"name=Ada&kind=a&scope=public&__flora_csrf=csrf-value&__flora_csrf=csrf-value"[..],
                FormRejection::DuplicateField(FORM_CSRF_FIELD.to_string()),
            ),
            (
                &b"name=Ada&kind=a&scope=public&__flora_csrf=csrf-value&__flora_form_token=a&__flora_form_token=b"[..],
                FormRejection::DuplicateField(FORM_TOKEN_FIELD.to_string()),
            ),
        ] {
            let rejection = verify_submission_request(&policy(), &schema(), &token, &header, body)
                .expect_err("rejected");
            assert_eq!(rejection, expected, "{body:?}");
            assert_eq!(rejection.status(), expected.status());
        }
    }

    #[test]
    fn submission_requires_same_origin_csrf_and_token_binding() {
        let token = verified_token(1_000);

        let mut cross_origin = headers();
        cross_origin.insert(
            http::header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert_eq!(
            verify_submission_request(
                &policy(),
                &schema(),
                &token,
                &cross_origin,
                b"name=Ada&kind=a&scope=public"
            ),
            Err(FormRejection::CrossOrigin)
        );

        let mut no_csrf = headers();
        no_csrf.remove(http::header::COOKIE);
        assert!(matches!(
            verify_submission_request(
                &policy(),
                &schema(),
                &token,
                &no_csrf,
                b"name=Ada&kind=a&scope=public&__flora_csrf=csrf-value"
            ),
            Err(FormRejection::Csrf(CsrfError::MissingCookie))
        ));

        let mut other_schema = schema();
        other_schema.form_id = "other-form".to_string();
        assert_eq!(
            verify_submission_request(
                &policy(),
                &other_schema,
                &token,
                &headers(),
                b"name=Ada&kind=a&scope=public&__flora_csrf=csrf-value"
            ),
            Err(FormRejection::TokenBinding("form/route mismatch"))
        );
    }

    #[test]
    fn observed_form_matches_the_schema() {
        let forms = observe_forms(&rendered_form("/gov/forms/statement", "")).expect("forms");
        assert_eq!(forms.len(), 1);
        let form = &forms[0];
        assert_eq!(form.method, "post");
        assert_eq!(form.enctype.as_deref(), Some(FORM_ENCTYPE));
        assert_eq!(form.action, "/gov/forms/statement");
        assert_eq!(
            form.fields
                .iter()
                .map(|field| (field.name.as_str(), field.kind))
                .collect::<Vec<_>>(),
            vec![
                (FORM_ID_FIELD, FormFieldKind::Hidden),
                (FORM_TOKEN_FIELD, FormFieldKind::Hidden),
                (FORM_CSRF_FIELD, FormFieldKind::Hidden),
                (FORM_HONEYPOT_FIELD, FormFieldKind::Hidden),
                ("name", FormFieldKind::Text),
                ("kind", FormFieldKind::Select),
                ("body", FormFieldKind::TextArea),
                ("scope", FormFieldKind::Hidden),
            ]
        );
        assert_eq!(
            form.field("scope").and_then(|field| field.value.as_deref()),
            Some("public")
        );
        verify_rendered_forms("gov/forms/statement", &forms, &[schema()]).expect("verified");
    }

    #[test]
    fn compromised_upstream_mutations_are_rejected() {
        let reject = |html: &str| {
            let forms = observe_forms(html).expect("forms");
            verify_rendered_forms("gov/forms/statement", &forms, &[schema()])
        };

        // Injected hidden input.
        let html = rendered_form(
            "/gov/forms/statement",
            "<input type=\"hidden\" name=\"role\" value=\"admin\">",
        );
        assert_eq!(
            reject(&html),
            Err(FormRejection::UnknownField("role".to_string()))
        );

        // Hidden field value rewritten.
        let html = rendered_form("/gov/forms/statement", "").replace(
            "name=\"scope\" value=\"public\"",
            "name=\"scope\" value=\"admin\"",
        );
        assert_eq!(
            reject(&html),
            Err(FormRejection::FieldValueMismatch("scope".to_string()))
        );

        // Action swapped to another origin.
        let html = rendered_form("https://evil.example/collect", "");
        assert_eq!(
            reject(&html),
            Err(FormRejection::ActionMismatch {
                expected: "/gov/forms/statement".to_string(),
                actual: "https://evil.example/collect".to_string(),
            })
        );

        // Field renamed.
        let html =
            rendered_form("/gov/forms/statement", "").replace("name=\"kind\"", "name=\"type\"");
        assert_eq!(
            reject(&html),
            Err(FormRejection::UnknownField("type".to_string()))
        );

        // Field type changed from text to a control the shell does not accept.
        let html = rendered_form("/gov/forms/statement", "")
            .replace("type=\"text\" name=\"name\"", "type=\"file\" name=\"name\"");
        assert!(matches!(
            observe_forms(&html),
            Err(FormInspectionError::UnsupportedControl(_))
        ));

        // GET instead of POST.
        let html =
            rendered_form("/gov/forms/statement", "").replace("method=\"post\"", "method=\"get\"");
        assert_eq!(
            reject(&html),
            Err(FormRejection::MethodNotPost("get".to_string()))
        );

        // Missing CSRF hidden field.
        let html = rendered_form("/gov/forms/statement", "").replace(
            &format!("name=\"{FORM_CSRF_FIELD}\""),
            "name=\"csrf_other\"",
        );
        assert_eq!(
            reject(&html),
            Err(FormRejection::MissingSecurityField(FORM_CSRF_FIELD))
        );

        // Missing form id.
        let html = rendered_form("/gov/forms/statement", "")
            .replace(&format!("name=\"{FORM_ID_FIELD}\""), "name=\"form\"");
        assert_eq!(
            reject(&html),
            Err(FormRejection::MissingFormId(
                "/gov/forms/statement".to_string()
            ))
        );

        // A form with no shell schema at all.
        let html = rendered_form("/gov/forms/statement", "")
            .replace("value=\"statement-request\"", "value=\"ghost-form\"");
        assert_eq!(
            reject(&html),
            Err(FormRejection::UnboundForm("ghost-form".to_string()))
        );
    }

    #[test]
    fn meta_refresh_never_reaches_the_rendered_form() {
        let policy = UpstreamHtmlPolicy::shell_default();
        let mutated = rendered_form("/gov/forms/statement", "").replace(
            "<label",
            "<meta http-equiv=\"refresh\" content=\"0;url=https://evil.example\"><label",
        );
        let output =
            rewrite_fragment(&mutated, &policy, RewriteLimits::default()).expect("rewrite");
        assert!(!output.html.to_ascii_lowercase().contains("meta"));
        let forms = observe_forms(&output.html).expect("forms");
        verify_rendered_forms("gov/forms/statement", &forms, &[schema()]).expect("verified");
    }

    #[test]
    fn sanitized_rewriter_output_keeps_the_contract() {
        let policy = UpstreamHtmlPolicy::shell_default();
        let output = rewrite_fragment(
            &rendered_form("/gov/forms/statement", ""),
            &policy,
            RewriteLimits::default(),
        )
        .expect("rewrite");
        let forms = observe_forms(&output.html).expect("forms");
        verify_rendered_forms("gov/forms/statement", &forms, &[schema()]).expect("verified");
    }

    #[test]
    fn missing_security_field_is_reported() {
        let html = rendered_form("/gov/forms/statement", "").replace(
            &format!(
                "<input type=\"hidden\" name=\"{FORM_TOKEN_FIELD}\" value=\"f1.kid.payload.sig\">"
            ),
            "",
        );
        let forms = observe_forms(&html).expect("forms");
        assert_eq!(
            verify_rendered_forms("gov/forms/statement", &forms, &[schema()]),
            Err(FormRejection::MissingSecurityField(FORM_TOKEN_FIELD))
        );
        assert_eq!(
            FormRejection::MissingSecurityField(FORM_TOKEN_FIELD).status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            FormRejection::MalformedBody.status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(FormRejection::CrossOrigin.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn post_flow_answers_303_and_rerenders() {
        let redirect =
            redirect_after_post(&policy(), "/gov/forms/statement?saved=1").expect("redirect");
        assert_eq!(redirect.status(), POST_REDIRECT_STATUS);
        assert_eq!(redirect.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            redirect
                .headers()
                .get(http::header::LOCATION)
                .and_then(|value| value.to_str().ok()),
            Some("/gov/forms/statement?saved=1")
        );
        assert_eq!(
            redirect
                .headers()
                .get(http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            redirect_after_post(&policy(), "https://evil.example/")
                .expect_err("rejected")
                .status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );

        let response = rerender_form(&policy(), NONCE, "<p>invalid</p>").expect("rerender");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(http::header::CONTENT_SECURITY_POLICY)
                .and_then(|value| value.to_str().ok())
                .expect("csp")
                .contains(&format!("'nonce-{NONCE}'"))
        );
        assert_eq!(
            response
                .headers()
                .get(http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
    }

    #[tokio::test]
    async fn rejection_response_is_static_and_not_cacheable() {
        use http_body_util::BodyExt;
        for (rejection, status) in [
            (FormRejection::CrossOrigin, StatusCode::FORBIDDEN),
            (
                FormRejection::UnknownField("evil<script>".to_string()),
                StatusCode::FORBIDDEN,
            ),
            (FormRejection::MalformedBody, StatusCode::BAD_REQUEST),
        ] {
            let response = rejection_response(&rejection);
            assert_eq!(response.status(), status);
            assert_eq!(
                response
                    .headers()
                    .get(http::header::CACHE_CONTROL)
                    .and_then(|value| value.to_str().ok()),
                Some("no-store")
            );
            assert_eq!(
                response
                    .headers()
                    .get("x-content-type-options")
                    .and_then(|value| value.to_str().ok()),
                Some("nosniff")
            );
            let body = response
                .into_body()
                .collect()
                .await
                .expect("body")
                .to_bytes();
            let body = String::from_utf8(body.to_vec()).expect("utf8");
            assert!(
                !body.contains("evil"),
                "attacker text was reflected: {body}"
            );
        }
    }
}
