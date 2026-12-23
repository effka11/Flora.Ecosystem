/**
 * In-memory account password handoff for the current app process.
 *
 * The login/verify forms already hold the proven account password and the v2 provisioning
 * runtime needs it once to seal the first backup or open an existing password-based backup.
 * Keeping it in memory only (never storage, logs or React persistence), with a short TTL, lets
 * the automatic pass finish without asking again while still requiring the password after a
 * process restart.
 */

const TTL_MS = 5 * 60 * 1000;

type Entry = Readonly<{ password: string; expiresAt: number }>;

const entries = new Map<string, Entry>();

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

export function setV2AccountPassword(ownerUserUuid: string, password: string): void {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  if (password.trim().length === 0) {
    entries.delete(owner);
    return;
  }
  entries.set(owner, { password, expiresAt: Date.now() + TTL_MS });
}

export function peekV2AccountPassword(ownerUserUuid: string): string | null {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return null;
  const entry = entries.get(owner);
  if (!entry) return null;
  if (entry.expiresAt <= Date.now()) {
    entries.delete(owner);
    return null;
  }
  return entry.password;
}

export function clearV2AccountPassword(ownerUserUuid: string): void {
  const owner = normalizeOwner(ownerUserUuid);
  if (owner) entries.delete(owner);
}

export function clearAllV2AccountPasswords(): void {
  entries.clear();
}
