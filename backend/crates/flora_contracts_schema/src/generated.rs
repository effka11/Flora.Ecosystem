//! Checked-in `typify` output.
//!
//! The bridge and FSCP manifest files live in `generated/` (outside `src/`), the shared-shell
//! contract modules live in `apps/_shared/server/schema/`, and the client epoch-check, feed,
//! messaging, notification and communities copies live in `flora_client_api_contracts/src/generated/`;
//! all are pulled in with `include!`, so `cargo fmt --all` never reformats generated code. Regenerate with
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

#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod auth_contract {
    include!("../generated/auth_contract.rs");
}

/// Generated copy owned by `flora-client-api-contracts`; included by path so both the producer's
/// fixture tests and the client crate compile exactly the checked-in bytes.
#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod epoch_check {
    include!(
        "../../../../products/flora_client/crates/flora_client_api_contracts/src/generated/epoch_check.rs"
    );
}

/// Generated copy owned by `flora-client-bridge-contracts` (P7-1a); included by path so both the
/// producer's fixture tests and the crate compile exactly the checked-in bytes.
#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod bridge_contracts {
    include!(
        "../../../../products/flora_client/crates/flora_client_bridge_contracts/src/generated/bridge.rs"
    );
}

/// Generated copy owned by `flora-client-api-contracts`; included by path so both the producer's
/// fixture tests and the client crate compile exactly the checked-in bytes.
#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod feed {
    include!(
        "../../../../products/flora_client/crates/flora_client_api_contracts/src/generated/feed.rs"
    );
}

/// Generated copy owned by `flora-client-api-contracts`; included by path so both the producer's
/// fixture tests and the client crate compile exactly the checked-in bytes.
#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod communities {
    include!(
        "../../../../products/flora_client/crates/flora_client_api_contracts/src/generated/communities.rs"
    );
}

/// Generated copy owned by `flora-client-api-contracts`; included by path so both the producer's
/// fixture tests and the client crate compile exactly the checked-in bytes.
#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod music {
    include!(
        "../../../../products/flora_client/crates/flora_client_api_contracts/src/generated/music.rs"
    );
}

/// Generated copy owned by `flora-client-api-contracts`; included by path so both the producer's
/// fixture tests and the client crate compile exactly the checked-in bytes.
#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod messaging_chat {
    include!(
        "../../../../products/flora_client/crates/flora_client_api_contracts/src/generated/messaging_chat.rs"
    );
}

/// Generated copy owned by `flora-client-api-contracts`; included by path so both the producer's
/// fixture tests and the client crate compile exactly the checked-in bytes.
#[allow(
    dead_code,
    unused_qualifications,
    non_camel_case_types,
    rustdoc::broken_intra_doc_links,
    clippy::all
)]
pub mod notifications {
    include!(
        "../../../../products/flora_client/crates/flora_client_api_contracts/src/generated/notifications.rs"
    );
}
