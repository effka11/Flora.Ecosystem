//! `flora-client-api-contracts` — client-facing REST/SSE DTO contracts of the functional product
//! Flora.Client.
//!
//! Owner: `Flora.Client`. Placement and DTO ownership: `next-architecture.md` §5; crate rules:
//! `architecture.md` §2.3. This is the contracts layer — types and constants only, no business
//! logic, no I/O, no dependency on other workspace crates.
//!
//! Deliberately absent in this scaffold (`documents/plan/w0b-scaffold-plan.md` §3, item P1-2):
//!
//! - generated REST/SSE DTOs, `ClientError` and their checked-in codegen — P2-S1/P2-S2;
//! - `ClientCacheSnapshot` — P1-6, schema SoT in `artifacts/contracts/shell`;
//! - bridge command/event DTOs — separate crate `flora-client-bridge-contracts`, P7-1a.
//!
//! Generated types arrive with provenance `generated` and are never hand-mirrored
//! (`next-architecture.md` §5), so nothing here anticipates their shape.

/// Schema-version marker of the client API contract surface.
///
/// Scaffold value: `1`. It versions the contract surface this crate owns once the generated
/// REST/SSE DTOs land (P2-S1/P2-S2); until then it marks the scaffold alone and is published as is.
pub const CONTRACT_SCHEMA_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_schema_version_is_pinned() {
        assert_eq!(CONTRACT_SCHEMA_VERSION, 1);
    }
}
