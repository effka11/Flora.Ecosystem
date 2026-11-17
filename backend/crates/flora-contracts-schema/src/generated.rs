//! Checked-in `typify` output.
//!
//! The bridge and FSCP manifest files live in `generated/` (outside `src/`) and the shared-shell
//! contract modules live in `apps/_shared/server/schema/`; all are pulled in with `include!`, so
//! `cargo fmt --all` never reformats generated code. Regenerate with
//! `cargo run -p flora-contracts-schema -- generate`; `generate --check` fails on drift.
//!
//! The `allow` attributes cover output that only a consumer of the DTOs needs: the
//! `flora-client-bridge-contracts` consumer lands in P7-1a, the `apps/_shared/server` consumer in
//! P4-2a, and hand-written helpers generated alongside the structs are otherwise dead in this
//! crate. Doc links written for the source type do not resolve inside the generated module, hence
//! the `rustdoc` allow.

#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod bridge_abi_version {
    include!("../generated/bridge_abi_version.rs");
}

#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod fscp_contracts_manifest {
    include!("../generated/fscp_contracts_manifest.rs");
}

#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod shell_contract {
    include!("../../../../apps/_shared/server/schema/shell_contract.rs");
}

#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod bff_policy {
    include!("../../../../apps/_shared/server/schema/bff_policy.rs");
}
