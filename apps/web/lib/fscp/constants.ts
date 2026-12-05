/** Fixed bootstrap epoch until real key epochs exist on the server (FSCP v1 wire). */
export const FSCP_BOOTSTRAP_KEY_EPOCH_ID = "00000000-0000-4000-8000-000000000001";

/** Agreed sentinel for a 1:1 bootstrap when the account has no `device_uuid` yet. */
export const FSCP_BOOTSTRAP_DEVICE_UUID = "00000000-0000-4000-8000-000000000002";

/** Production namespace of the Social web origin (`legacy_state_migration.md` §2.1). */
export const FSCP_PRODUCTION_PROFILE_ID = "social.web.v1";

/** Production namespace of the sealed FCS-2 (`fscp.v2`) store of the Social web origin. */
export const FSCP_V2_PRODUCTION_PROFILE_ID = "social.web.v2";

export const FSCP_WIRE_PREFIX = "fscp1:";

export const FLORA_UUID_NAMESPACE = "6ba7b810-9dad-11d1-80b4-00c04fd430c8";
