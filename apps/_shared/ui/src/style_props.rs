//! CSP-safe dynamic style values for `flora-ui`.
//!
//! `style-src-attr 'none'` forbids inline `style` attributes and direct
//! `style.color = …` assignments. Dynamic values are written as CSS custom
//! properties (`--flora-*`) through [`StyleProps`]; the host applies them with
//! `style.setProperty`, never by concatenating raw CSS.

use std::collections::BTreeMap;

use thiserror::Error;

/// One validated set of `--flora-*` custom properties.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleProps {
    values: BTreeMap<String, String>,
}

impl StyleProps {
    /// Empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets one `--flora-*` custom property.
    ///
    /// # Errors
    ///
    /// Returns [`StylePropError`] for a non-`--flora-` name, characters that
    /// could escape the declaration, or CSS functions that load/compute
    /// external resources.
    pub fn set(
        &mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), StylePropError> {
        let name = name.into();
        let value = value.into();
        if !valid_name(&name) {
            return Err(StylePropError::InvalidName(name));
        }
        if !valid_value(&value) {
            return Err(StylePropError::InvalidValue(name));
        }
        self.values.insert(name, value);
        Ok(())
    }

    /// Reads one property.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// Deterministic `name:value;` string for hosts that build a stylesheet.
    #[must_use]
    pub fn to_css(&self) -> String {
        let mut css = String::new();
        for (name, value) in &self.values {
            css.push_str(name);
            css.push(':');
            css.push_str(value);
            css.push(';');
        }
        css
    }
}

/// Validation error for custom properties.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum StylePropError {
    /// The name is not a `--flora-*` custom property.
    #[error("invalid style property name {0:?}")]
    InvalidName(String),
    /// The value could escape the declaration or load external resources.
    #[error("invalid style property value for {0:?}")]
    InvalidValue(String),
}

fn valid_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("--flora-") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

fn valid_value(value: &str) -> bool {
    !value.is_empty()
        && !value.chars().any(char::is_control)
        && !value
            .chars()
            .any(|ch| matches!(ch, ';' | '{' | '}' | '"' | '\'' | '\\' | '<' | '>'))
        && !value.contains("url(")
        && !value.contains("expression(")
        && !value.contains("@import")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_flora_custom_properties() {
        let mut props = StyleProps::new();
        props
            .set("--flora-accent", "var(--flora-white-template)")
            .expect("var");
        props.set("--flora-sPx-18", "18px").expect("size");
        props.set("--flora-grid-step", "15px").expect("grid step");
        assert_eq!(
            props.get("--flora-accent"),
            Some("var(--flora-white-template)")
        );
        assert_eq!(
            props.to_css(),
            "--flora-accent:var(--flora-white-template);--flora-grid-step:15px;--flora-sPx-18:18px;"
        );
    }

    #[test]
    fn rejects_direct_properties_and_injection() {
        let mut props = StyleProps::new();
        assert_eq!(
            props.set("color", "red"),
            Err(StylePropError::InvalidName("color".to_string()))
        );
        assert_eq!(
            props.set("--other", "red"),
            Err(StylePropError::InvalidName("--other".to_string()))
        );
        for value in ["red; background: blue", "url(https://x)", "a{b}", "a\"b"] {
            assert_eq!(
                props.set("--flora-x", value),
                Err(StylePropError::InvalidValue("--flora-x".to_string())),
                "{value}"
            );
        }
    }
}
