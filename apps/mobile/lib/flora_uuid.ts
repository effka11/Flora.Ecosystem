import { v4 as uuidv4, v7 as uuidv7 } from "uuid";

/** Random UUID v7 (time-ordered). */
export function floraNewUuid(): string {
  return uuidv7();
}

/** Random UUID v4, the version the v2 kernel pins for protocol-minted pre-key ids. */
export function floraNewUuidV4(): string {
  return uuidv4();
}
