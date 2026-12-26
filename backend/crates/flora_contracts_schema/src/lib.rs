//! Contract-schema producer named in [`next_architecture.md`](../../../next_architecture.md) §5.
//!
//! Schemas are derived from `*-contracts` types with `schemars`, Rust DTOs are generated
//! from those schemas with `typify`, TypeScript aliases are rendered from the same schemas, and
//! every result is checked in (`artifacts/contracts/**`, `backend/crates/flora_contracts_schema/generated/**`,
//! `products/flora_client/crates/flora_client_api_contracts/src/generated/**`,
//! `packages/flora_client_core/src/contracts/generated/**`).
//! Generation is a developer/CI action — `cargo run -p flora-contracts-schema -- generate` —
//! never `build.rs`, and it never reaches the network.
//!
//! Layout, fixture policy and job semantics: `documents/plan/w0b_scaffold_plan.md` §1.

pub mod generated;
pub mod instance;
pub mod kotlin;
pub mod schema;
pub mod typescript;
