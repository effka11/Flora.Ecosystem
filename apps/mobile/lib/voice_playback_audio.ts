/**
 * Chat-voice URI helpers.
 *
 * The native `flora-audio` recorder and player own the platform audio session,
 * so the voice path has no `setAudioModeAsync` calls left.
 */

/** Bare filesystem paths must be `file://` or Android treats them as raw resources. */
export function normalizePlayableAudioUri(uri: string): string {
  const t = uri.trim();
  if (!t) return t;
  if (t.startsWith("file:")) {
    return t.replace(/^file:\/+/i, "file:///");
  }
  if (/^[a-z][a-z0-9+.-]*:/i.test(t)) return t;
  if (t.startsWith("/")) return `file://${t}`;
  return t;
}
