//! Structural JSON Schema 2020-12 instance validation over the subset the contract artifacts use.
//!
//! Where a contract has generated Rust, `contract-schema` validates its fixtures against the
//! generated type — that covers `serde` fidelity. `media-signing-contracts` owns hand-authored
//! Rust DTOs, so its fixtures are checked against the schema itself instead; the same validator
//! backs the schema side of the auth and epoch-check fixtures.
//!
//! Fail-closed by design: every keyword outside the supported subset is an error, never a
//! silent pass. A contract that starts using an unvalidated keyword must extend this module.
//!
//! Supported: `$ref` (local `#/$defs/*`), `type` (string or array), `enum`, `const`, `anyOf`,
//! `required`, `properties`, `additionalProperties` (boolean or schema), `items`, `minItems`,
//! `maxItems`, `uniqueItems`, `minimum`, `maximum`, `minLength`, `maxLength`, `pattern`.
//! Non-assertion keywords (`$schema`, `$defs`, `title`, `description`, `default`, `examples`,
//! `deprecated`, `format`, `x-*`) are ignored.

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Validate `instance` against `schema`, resolving `$ref` against `root`.
///
/// `source` names the schema (for example `artifacts/contracts/auth/auth.schema.json#/$defs/LoginRequest`)
/// and appears in every error message.
pub fn validate_instance(
    source: &str,
    root: &Value,
    schema: &Value,
    instance: &Value,
) -> Result<()> {
    validate(source, root, schema, instance, "$")
}

fn validate(source: &str, root: &Value, schema: &Value, instance: &Value, at: &str) -> Result<()> {
    let object = schema
        .as_object()
        .with_context(|| format!("{source}: subschema at {at} must be an object"))?;

    if let Some(reference) = object.get("$ref") {
        let reference = reference
            .as_str()
            .with_context(|| format!("{source}: $ref at {at} must be a string"))?;
        for keyword in object.keys() {
            if keyword != "$ref" && !is_annotation(keyword) {
                bail!("{source}: $ref at {at} cannot be combined with {keyword}");
            }
        }
        let resolved = resolve_ref(source, root, reference, at)?;
        return validate(source, root, resolved, instance, at);
    }

    if let Some(types) = object.get("type") {
        let matched = match types {
            Value::Array(names) => names.iter().any(|name| {
                name.as_str()
                    .is_some_and(|name| instance_is_type(instance, name))
            }),
            Value::String(name) => instance_is_type(instance, name),
            _ => bail!("{source}: type at {at} must be a string or an array of strings"),
        };
        if !matched {
            bail!("{source}: instance at {at} has the wrong type for {types}");
        }
    }

    if let Some(values) = object.get("enum") {
        let values = values
            .as_array()
            .with_context(|| format!("{source}: enum at {at} must be an array"))?;
        if !values.iter().any(|value| value == instance) {
            bail!("{source}: instance at {at} is not one of the enum values");
        }
    }

    if let Some(expected) = object.get("const")
        && expected != instance
    {
        bail!("{source}: instance at {at} must be {expected}");
    }

    if let Some(branches) = object.get("anyOf") {
        let branches = branches
            .as_array()
            .with_context(|| format!("{source}: anyOf at {at} must be an array"))?;
        if branches.is_empty() {
            bail!("{source}: anyOf at {at} must declare at least one branch");
        }
        let mut failures = Vec::new();
        let mut matched = false;
        for branch in branches {
            match validate(source, root, branch, instance, at) {
                Ok(()) => {
                    matched = true;
                    break;
                }
                Err(error) => failures.push(error.to_string()),
            }
        }
        if !matched {
            bail!(
                "{source}: instance at {at} matches no anyOf branch ({})",
                failures.join("; ")
            );
        }
    }

    if let Some(minimum) = object.get("minimum") {
        require_number(source, at, "minimum", minimum, instance, Order::AtLeast)?;
    }
    if let Some(maximum) = object.get("maximum") {
        require_number(source, at, "maximum", maximum, instance, Order::AtMost)?;
    }
    if let Some(minimum) = object.get("minLength") {
        require_length(source, at, "minLength", minimum, instance, Order::AtLeast)?;
    }
    if let Some(maximum) = object.get("maxLength") {
        require_length(source, at, "maxLength", maximum, instance, Order::AtMost)?;
    }
    if let Some(pattern) = object.get("pattern") {
        let pattern = pattern
            .as_str()
            .with_context(|| format!("{source}: pattern at {at} must be a string"))?;
        if let Some(value) = instance.as_str() {
            let regex = regress::Regex::with_flags(pattern, "u")
                .with_context(|| format!("{source}: invalid pattern {pattern} at {at}"))?;
            if regex.find(value).is_none() {
                bail!("{source}: instance at {at} violates pattern {pattern}");
            }
        }
    }

    if let Value::Object(fields) = instance {
        if let Some(required) = object.get("required") {
            let required = required
                .as_array()
                .with_context(|| format!("{source}: required at {at} must be an array"))?;
            for field in required {
                let field = field.as_str().with_context(|| {
                    format!("{source}: required entries at {at} must be strings")
                })?;
                if !fields.contains_key(field) {
                    bail!("{source}: instance at {at} is missing {field}");
                }
            }
        }
        let properties = match object.get("properties") {
            Some(properties) => Some(
                properties
                    .as_object()
                    .with_context(|| format!("{source}: properties at {at} must be an object"))?,
            ),
            None => None,
        };
        for (field, value) in fields {
            if let Some(property) = properties.and_then(|properties| properties.get(field)) {
                validate(source, root, property, value, &format!("{at}.{field}"))?;
                continue;
            }
            match object.get("additionalProperties") {
                Some(Value::Bool(false)) => {
                    bail!("{source}: instance at {at} has the unknown field {field}");
                }
                Some(Value::Bool(true)) | None => {}
                Some(additional) => {
                    validate(source, root, additional, value, &format!("{at}.{field}"))?;
                }
            }
        }
    }

    if let Value::Array(items) = instance {
        if let Some(minimum) = object.get("minItems") {
            require_items(source, at, "minItems", minimum, items, Order::AtLeast)?;
        }
        if let Some(maximum) = object.get("maxItems") {
            require_items(source, at, "maxItems", maximum, items, Order::AtMost)?;
        }
        if let Some(unique) = object.get("uniqueItems") {
            let unique = unique
                .as_bool()
                .with_context(|| format!("{source}: uniqueItems at {at} must be a boolean"))?;
            if unique {
                for (index, item) in items.iter().enumerate() {
                    if items[..index].contains(item) {
                        bail!("{source}: instance at {at}[{index}] duplicates an earlier item");
                    }
                }
            }
        }
    }

    if let (Value::Array(items), Some(item_schema)) = (instance, object.get("items")) {
        for (index, item) in items.iter().enumerate() {
            validate(source, root, item_schema, item, &format!("{at}[{index}]"))?;
        }
    }

    for keyword in object.keys() {
        if !is_supported(keyword) {
            bail!("{source}: the instance validator does not support {keyword} at {at}");
        }
    }
    Ok(())
}

enum Order {
    AtLeast,
    AtMost,
}

fn require_number(
    source: &str,
    at: &str,
    keyword: &str,
    bound: &Value,
    instance: &Value,
    order: Order,
) -> Result<()> {
    let bound = bound
        .as_f64()
        .with_context(|| format!("{source}: {keyword} at {at} must be a number"))?;
    let Some(value) = instance.as_f64() else {
        return Ok(());
    };
    let ok = match order {
        Order::AtLeast => value >= bound,
        Order::AtMost => value <= bound,
    };
    if !ok {
        bail!("{source}: instance at {at} violates {keyword} {bound}");
    }
    Ok(())
}

fn require_length(
    source: &str,
    at: &str,
    keyword: &str,
    bound: &Value,
    instance: &Value,
    order: Order,
) -> Result<()> {
    let bound = bound
        .as_u64()
        .with_context(|| format!("{source}: {keyword} at {at} must be a non-negative integer"))?;
    let Some(value) = instance.as_str() else {
        return Ok(());
    };
    let length = value.chars().count() as u64;
    let ok = match order {
        Order::AtLeast => length >= bound,
        Order::AtMost => length <= bound,
    };
    if !ok {
        bail!("{source}: instance at {at} violates {keyword} {bound}");
    }
    Ok(())
}

fn require_items(
    source: &str,
    at: &str,
    keyword: &str,
    bound: &Value,
    items: &[Value],
    order: Order,
) -> Result<()> {
    let bound = bound
        .as_u64()
        .with_context(|| format!("{source}: {keyword} at {at} must be a non-negative integer"))?;
    let length = items.len() as u64;
    let ok = match order {
        Order::AtLeast => length >= bound,
        Order::AtMost => length <= bound,
    };
    if !ok {
        bail!("{source}: instance at {at} violates {keyword} {bound}");
    }
    Ok(())
}

fn resolve_ref<'a>(source: &str, root: &'a Value, reference: &str, at: &str) -> Result<&'a Value> {
    let name = reference.strip_prefix("#/$defs/").with_context(|| {
        format!("{source}: $ref {reference} at {at} is not a local $defs reference")
    })?;
    if name.is_empty() || name.contains('/') {
        bail!("{source}: $ref {reference} at {at} must name one $defs entry");
    }
    root.get("$defs")
        .and_then(Value::as_object)
        .and_then(|defs| defs.get(name))
        .with_context(|| format!("{source}: $ref {reference} at {at} is not declared in $defs"))
}

fn instance_is_type(instance: &Value, name: &str) -> bool {
    match name {
        "null" => instance.is_null(),
        "boolean" => instance.is_boolean(),
        "object" => instance.is_object(),
        "array" => instance.is_array(),
        "string" => instance.is_string(),
        "number" => instance.is_number(),
        // `is_i64`/`is_u64` reject `1.5` and `1.0`; JSON Schema counts both as non-integers.
        "integer" => instance.is_i64() || instance.is_u64(),
        _ => false,
    }
}

fn is_annotation(keyword: &str) -> bool {
    keyword.starts_with("x-")
        || matches!(
            keyword,
            "$schema"
                | "$defs"
                | "title"
                | "description"
                | "default"
                | "examples"
                | "deprecated"
                | "format"
        )
}

fn is_supported(keyword: &str) -> bool {
    is_annotation(keyword)
        || matches!(
            keyword,
            "$ref"
                | "type"
                | "enum"
                | "const"
                | "anyOf"
                | "required"
                | "properties"
                | "additionalProperties"
                | "items"
                | "minItems"
                | "maxItems"
                | "uniqueItems"
                | "minimum"
                | "maximum"
                | "minLength"
                | "maxLength"
                | "pattern"
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn document() -> Value {
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$defs": {
                "Scope": { "type": "string", "enum": ["public", "user"] },
                "Request": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["mediaId", "ttlSeconds", "scope"],
                    "properties": {
                        "mediaId": { "type": "string", "minLength": 1 },
                        "ttlSeconds": { "type": "integer", "minimum": 1, "maximum": 3600 },
                        "scope": { "$ref": "#/$defs/Scope" },
                        "items": {
                            "type": "array",
                            "items": { "$ref": "#/$defs/Request" }
                        }
                    }
                }
            }
        })
    }

    #[test]
    fn accepts_a_matching_instance() {
        let schema = document();
        let request = &schema["$defs"]["Request"];
        let instance = json!({ "mediaId": "msg_1", "ttlSeconds": 60, "scope": "user" });

        validate_instance("test", &schema, request, &instance).expect("instance matches");
    }

    #[test]
    fn rejects_unknown_fields_bounds_and_missing_fields() {
        let schema = document();
        let request = &schema["$defs"]["Request"];
        let cases = [
            (
                "unknown field",
                json!({ "mediaId": "m", "ttlSeconds": 60, "scope": "user", "x": 1 }),
            ),
            (
                "ttl below minimum",
                json!({ "mediaId": "m", "ttlSeconds": 0, "scope": "user" }),
            ),
            (
                "ttl above maximum",
                json!({ "mediaId": "m", "ttlSeconds": 3601, "scope": "user" }),
            ),
            (
                "empty id",
                json!({ "mediaId": "", "ttlSeconds": 60, "scope": "user" }),
            ),
            (
                "unknown enum value",
                json!({ "mediaId": "m", "ttlSeconds": 60, "scope": "group" }),
            ),
            ("missing scope", json!({ "mediaId": "m", "ttlSeconds": 60 })),
            (
                "fractional integer",
                json!({ "mediaId": "m", "ttlSeconds": 1.5, "scope": "user" }),
            ),
        ];

        for (case, instance) in cases {
            assert!(
                validate_instance("test", &schema, request, &instance).is_err(),
                "case {case} must be rejected"
            );
        }
    }

    #[test]
    fn rejects_keywords_it_cannot_enforce() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$defs": { "T": { "oneOf": [{ "type": "string" }] } }
        });
        let instance = json!("x");

        assert!(
            validate_instance("test", &schema, &schema["$defs"]["T"], &instance).is_err(),
            "oneOf must fail instead of being ignored"
        );
    }

    #[test]
    fn accepts_the_null_branch_of_a_nullable_reference() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$defs": {
                "Video": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["videoUuid"],
                    "properties": { "videoUuid": { "type": "string" } }
                },
                "Nullable": {
                    "anyOf": [
                        { "$ref": "#/$defs/Video" },
                        { "type": "null" }
                    ]
                }
            }
        });
        let nullable = &schema["$defs"]["Nullable"];

        validate_instance("test", &schema, nullable, &json!(null)).expect("null branch matches");
        validate_instance("test", &schema, nullable, &json!({ "videoUuid": "v" }))
            .expect("reference branch matches");
        assert!(
            validate_instance("test", &schema, nullable, &json!({ "videoUuid": 1 })).is_err(),
            "every branch must be checked"
        );
    }

    #[test]
    fn enforces_item_bounds_and_uniqueness() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$defs": {
                "Kinds": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kinds"],
                    "properties": {
                        "kinds": {
                            "type": "array",
                            "items": { "type": "string", "enum": ["a", "b"] },
                            "minItems": 1,
                            "maxItems": 2,
                            "uniqueItems": true
                        }
                    }
                }
            }
        });
        let kinds = &schema["$defs"]["Kinds"];

        validate_instance("test", &schema, kinds, &json!({ "kinds": ["a"] }))
            .expect("one item is inside the bounds");
        validate_instance("test", &schema, kinds, &json!({ "kinds": ["a", "b"] }))
            .expect("two items are inside the bounds");
        for (case, instance) in [
            ("empty", json!({ "kinds": [] })),
            ("too many", json!({ "kinds": ["a", "b", "a"] })),
            ("duplicate", json!({ "kinds": ["a", "a"] })),
        ] {
            assert!(
                validate_instance("test", &schema, kinds, &instance).is_err(),
                "case {case} must be rejected"
            );
        }
    }
}
