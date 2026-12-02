import { v7 as uuidv7 } from "uuid";

/** Random UUID v7 (time-ordered). For the v5 DM derivation use `dmConversationUuid` from `@flora/client-core/fscp`. */
export function floraNewUuid(): string {
  return uuidv7();
}
