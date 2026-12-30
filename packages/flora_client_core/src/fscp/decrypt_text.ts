/**
 * Canonical user-facing text of a decrypt failure.
 *
 * This module intentionally has no imports: portable UI helpers (chat list previews, thread
 * labels) need the string without pulling in the wasm loader, which the mobile Hermes bundle
 * cannot parse. The wasm facade re-exports the same constant, so every consumer keeps one source
 * of truth.
 */
export const FSCP_DECRYPT_ERROR_TEXT = "Не удалось расшифровать";
