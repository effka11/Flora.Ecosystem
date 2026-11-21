//! [`AttemptOutcome`] rendered for the wasm boundary.

use flora_client::AttemptOutcome;

/// Describe one attempt outcome as JSON.
///
/// Every field is drawn from a closed vocabulary — an attempt number, a delay in milliseconds, a
/// boolean and the stable [`flora_client::TransportFailureClass`] label — so the rendering needs
/// no string escaping. The shape is stable for the JS glue:
///
/// - `{"kind":"reconnect","attempt":N,"afterMs":M,"resync":true|false}`
/// - `{"kind":"fatal","class":"transient"|"not_found"|"permanent"}`
/// - `{"kind":"unknown"}` for an outcome variant this crate does not know yet
///   ([`AttemptOutcome`] is non-exhaustive).
pub fn outcome_json(outcome: &AttemptOutcome) -> String {
    match outcome {
        AttemptOutcome::Reconnect {
            attempt,
            after_ms,
            resync,
        } => format!(
            "{{\"kind\":\"reconnect\",\"attempt\":{attempt},\"afterMs\":{after_ms},\"resync\":{resync}}}"
        ),
        AttemptOutcome::Fatal { class } => {
            format!("{{\"kind\":\"fatal\",\"class\":\"{}\"}}", class.as_str())
        }
        _ => "{\"kind\":\"unknown\"}".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flora_client::TransportFailureClass;

    #[test]
    fn reconnect_names_the_next_attempt_and_delay() {
        let json = outcome_json(&AttemptOutcome::Reconnect {
            attempt: 3,
            after_ms: 1500,
            resync: true,
        });
        assert_eq!(
            json,
            "{\"kind\":\"reconnect\",\"attempt\":3,\"afterMs\":1500,\"resync\":true}"
        );
    }

    #[test]
    fn fatal_carries_the_stable_class_label() {
        let json = outcome_json(&AttemptOutcome::Fatal {
            class: TransportFailureClass::NotFound,
        });
        assert_eq!(json, "{\"kind\":\"fatal\",\"class\":\"not_found\"}");
    }
}
