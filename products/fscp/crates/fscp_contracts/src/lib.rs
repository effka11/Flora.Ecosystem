//! FSCP contracts — shared constants for the functional product.
//! Spec: `documents/fscp/FSCP.md`. Server validation lives in `fscp-core`.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Wire prefix `fscp1:`.
pub const WIRE_PREFIX: &str = "fscp1:";

/// Wire prefix группового конверта FSCP-G v1 (`fscpg1:`) — отдельная спецификация,
/// DM-валидатор v1 такие wire отклоняет целиком.
pub const GROUP_WIRE_PREFIX: &str = "fscpg1:";

/// Максимум участников группы FSCP-G v1 (включая отправителя). Паритет
/// `FSCP_GROUP_MAX_MEMBERS` в `@flora/fscp`.
pub const GROUP_MAX_MEMBERS: usize = 128;

/// Wire prefix конверта организатора чатов FSCP-ORG v1 (`fscporg1:`) —
/// зашифрованное состояние папок/архива, сервер хранит opaque blob.
pub const ORGANIZER_WIRE_PREFIX: &str = "fscporg1:";

/// Bootstrap key epoch FSCP v1.
pub const BOOTSTRAP_KEY_EPOCH_ID: Uuid = uuid::uuid!("00000000-0000-4000-8000-000000000001");

/// Bootstrap device sentinel FSCP v1 — паритет `FSCP_BOOTSTRAP_DEVICE_UUID` (TS).
/// Не является записью `user_device_keys`: device-policy проверки его пропускают.
pub const BOOTSTRAP_DEVICE_UUID: Uuid = uuid::uuid!("00000000-0000-4000-8000-000000000002");

/// Contract manifest / version envelope of the FSCP contract surface.
///
/// This is **not** an FSCP wire message: it is never emitted into or parsed from a
/// `fscp1:` / `fscpg1:` / `fscporg1:` envelope. It is the schema-exported manifest that
/// `flora-contracts-schema` turns into `artifacts/contracts/fscp-contracts.schema.json`
/// plus checked-in Rust codegen (`next_architecture.md` §5), so the wire prefixes and the
/// group bound travel with the schema version they belong to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub struct FscpContractsManifest {
    /// Manifest schema version — [`FscpContractsManifest::current`] publishes `1`.
    pub schema_version: u32,
    /// [`WIRE_PREFIX`] of the FSCP v1 direct-message envelope.
    pub wire_prefix: String,
    /// [`GROUP_WIRE_PREFIX`] of the FSCP-G v1 group envelope.
    pub group_wire_prefix: String,
    /// [`ORGANIZER_WIRE_PREFIX`] of the FSCP-ORG v1 organizer envelope.
    pub organizer_wire_prefix: String,
    /// [`GROUP_MAX_MEMBERS`] as it appears in the manifest.
    pub group_max_members: u32,
}

/// Schema version published by [`FscpContractsManifest::current`].
const MANIFEST_SCHEMA_VERSION: u32 = 1;

impl FscpContractsManifest {
    /// Manifest of the contracts in this crate: schema version `1` plus the constants above.
    pub fn current() -> Self {
        Self {
            schema_version: MANIFEST_SCHEMA_VERSION,
            wire_prefix: WIRE_PREFIX.to_owned(),
            group_wire_prefix: GROUP_WIRE_PREFIX.to_owned(),
            organizer_wire_prefix: ORGANIZER_WIRE_PREFIX.to_owned(),
            group_max_members: GROUP_MAX_MEMBERS as u32,
        }
    }
}
