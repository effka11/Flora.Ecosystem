/**
 * Profile failure shared by the v1 facade and its v2 modules.
 *
 * The error lives in its own module so `v2_facade` can reject an invalid owner without importing
 * `./facade`; `facade.ts` re-exports it so every existing importer keeps its entry point.
 */

/** Explicit profile failure; the chat surfaces its message instead of falling back to TS crypto. */
export class FscpFacadeProfileError extends Error {
  readonly code: "invalid-owner" | "missing-profile";

  constructor(code: FscpFacadeProfileError["code"], message: string) {
    super(message);
    this.name = "FscpFacadeProfileError";
    this.code = code;
  }
}
