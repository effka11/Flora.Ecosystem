//! Contract-schema producer named in [`next-architecture.md`](../../../next-architecture.md) §5.
//!
//! Schemas are derived from `*-contracts` types with `schemars`, Rust DTOs are generated
//! from those schemas with `typify`, TypeScript aliases are rendered from the same schemas, and
//! every result is checked in (`artifacts/contracts/**`, `backend/crates/flora-contracts-schema/generated/**`,
//! `products/flora-client/crates/flora-client-api-contracts/src/generated/**`,
//! `packages/flora-client-core/src/contracts/generated/**`).
//! Generation is a developer/CI action — `cargo run -p flora-contracts-schema -- generate` —
//! never `build.rs`, and it never reaches the network.
//!
//! Layout, fixture policy and job semantics: `documents/plan/w0b-scaffold-plan.md` §1.

pub mod generated;
pub mod instance;
pub mod schema;
pub mod typescript;
