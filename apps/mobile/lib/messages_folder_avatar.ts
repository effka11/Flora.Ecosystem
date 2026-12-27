const MAX_AVATAR_URI_LENGTH = 512;

/**
 * Group folder avatars come from user/server data. Render only absolute HTTPS
 * URLs (no file/content/data/javascript schemes, credentials or non-default
 * ports), bounded in length; anything else falls back to the folder icon.
 */
export function safeGroupAvatarUri(uri: string | null | undefined): string | null {
  if (typeof uri !== "string") return null;
  const trimmed = uri.trim();
  if (trimmed.length === 0 || trimmed.length > MAX_AVATAR_URI_LENGTH) return null;
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" || url.hostname.length === 0) return null;
  if (url.username !== "" || url.password !== "") return null;
  if (url.port !== "" && url.port !== "443") return null;
  return url.toString();
}
