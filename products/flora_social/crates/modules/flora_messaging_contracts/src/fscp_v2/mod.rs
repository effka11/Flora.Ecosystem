//! FCS-2 (FSCP v2) контракты: wire/API-форма и стабильные значения
//! (`documents/security/fscp_v2.md` revision 21; задача `FCS2-3a-1`).
//!
//! Только DTO и константы. Валидатор, pre-key FSM и доступ к БД — `flora-messaging`
//! (`FCS2-3a-2`); portable-типы ядра (`KeyEpochPublicIdentity`, primitives) —
//! `fscp_core` (`FCS2-2`), mapping — `flora-messaging` (D48). Крейт контрактов от
//! `fscp_*` не зависит.
//!
//! v1 DTO этого крейта не меняются: v2-поверхность живёт отдельными типами с
//! суффиксом `V2`/`*V2Dto`.

mod backup;
mod devices;
mod epochs;
mod errors;
mod history_backup;
mod limits;
mod media;
mod preview;
mod recovery;

pub use backup::*;
pub use devices::*;
pub use epochs::*;
pub use errors::*;
pub use history_backup::*;
pub use limits::*;
pub use media::*;
pub use preview::*;
pub use recovery::*;

#[cfg(test)]
mod tests;
