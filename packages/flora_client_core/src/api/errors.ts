export class ApiRequestError extends Error {
  readonly status: number;
  /** Stable machine-readable code from API JSON `code` / `Code`, when present. */
  readonly code?: string;

  constructor(status: number, message: string, code?: string) {
    super(message);
    this.name = "ApiRequestError";
    this.status = status;
    if (code) this.code = code;
  }
}

export function isApiRequestError(err: unknown): err is ApiRequestError {
  return err instanceof ApiRequestError;
}

export function isUpgradeRequired(err: unknown): boolean {
  return isApiRequestError(err) && err.status === 426;
}

/** Fetch/network failure — not an HTTP error response from Flora.API. */
export function isNetworkError(err: unknown): boolean {
  if (isApiRequestError(err)) return false;
  if (err instanceof TypeError) return true;
  if (err instanceof Error && err.name === "AbortError") return true;
  return false;
}

/** Maximum characters of one server error text (error, detail or raw body) surfaced to callers. */
export const MAX_API_ERROR_TEXT_CHARS = 512;
/** Maximum characters of a server error `code` kept on the error; a longer value is dropped. */
export const MAX_API_ERROR_CODE_CHARS = 128;
/** Maximum characters read from a failed response body before the read stops. */
export const MAX_API_ERROR_BODY_CHARS = 16_384;

/** Elide `value` to at most `maxChars` code points, marking a cut with an ellipsis. */
export function elideErrorText(value: string, maxChars: number = MAX_API_ERROR_TEXT_CHARS): string {
  if (maxChars <= 0) return "";
  const codePoints = Array.from(value);
  if (codePoints.length <= maxChars) return value;
  return `${codePoints.slice(0, maxChars - 1).join("")}…`;
}

export type ParsedApiError = {
  message: string;
  code?: string;
};

type ApiErrorBody = {
  error?: string;
  Error?: string;
  code?: string;
  Code?: string;
  detail?: string;
  Detail?: string;
};

/** Parse Flora API error JSON (`error` / `code` + optional detail), bounding every server text. */
export function parseApiErrorBody(data: unknown, status: number): ParsedApiError {
  const o = data && typeof data === "object" ? (data as ApiErrorBody) : {};
  const baseRaw =
    (typeof o.error === "string" && o.error) ||
    (typeof o.Error === "string" && o.Error) ||
    `Ошибка ${status}`;
  const base = elideErrorText(baseRaw);
  const detailRaw = o.detail ?? o.Detail;
  const detail =
    typeof detailRaw === "string" && detailRaw.trim().length > 0
      ? elideErrorText(detailRaw.trim())
      : "";
  const message = detail && !base.includes(detail) ? `${base} (${detail})` : base;
  const codeRaw =
    (typeof o.code === "string" && o.code.trim()) ||
    (typeof o.Code === "string" && o.Code.trim()) ||
    "";
  const code = codeRaw.length <= MAX_API_ERROR_CODE_CHARS ? codeRaw : undefined;
  return code ? { message, code } : { message };
}

/**
 * Read at most {@link MAX_API_ERROR_BODY_CHARS} characters of a failed response body.
 *
 * The body is server-controlled: a streamed response stops at the bound and cancels the rest,
 * and environments without a body stream fall back to `text()` with the result still elided.
 */
export async function readBoundedErrorBody(r: Response): Promise<string> {
  const body = r.body;
  if (!body || typeof body.getReader !== "function") {
    const text = await r.text().catch(() => "");
    return elideErrorText(text, MAX_API_ERROR_BODY_CHARS);
  }
  let reader: ReadableStreamDefaultReader<Uint8Array>;
  try {
    reader = body.getReader();
  } catch {
    const text = await r.text().catch(() => "");
    return elideErrorText(text, MAX_API_ERROR_BODY_CHARS);
  }
  const decoder = new TextDecoder();
  let text = "";
  let truncated = false;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      text += decoder.decode(value, { stream: true });
      if (text.length >= MAX_API_ERROR_BODY_CHARS) {
        truncated = true;
        break;
      }
    }
    text += decoder.decode();
  } catch {
    truncated = true;
  } finally {
    if (truncated) {
      await reader.cancel().catch(() => {});
    } else {
      reader.releaseLock();
    }
  }
  return elideErrorText(text, MAX_API_ERROR_BODY_CHARS);
}

/** Elided body text of a failed response, for `ApiRequestError` messages built from raw text. */
export async function readBoundedErrorText(r: Response): Promise<string> {
  return elideErrorText(await readBoundedErrorBody(r));
}

/** Result of {@link readBoundedResponseBody}: decoded text plus whether the byte bound cut it. */
export type BoundedResponseBody = Readonly<{ text: string; truncated: boolean }>;

/**
 * Read at most `maxBytes` UTF-8 bytes of a response body.
 *
 * A response body is server-controlled: `response.text()`/`json()` buffers the whole stream before
 * any check. This reader consumes `response.body` chunk by chunk, stops at the byte bound, cancels
 * the remainder and reports `truncated` so the caller can reject a cut JSON document instead of
 * parsing it. Environments without a readable body stream fall back to `text()` and slice the
 * encoded bytes afterwards.
 */
export async function readBoundedResponseBody(
  r: Response,
  maxBytes: number,
): Promise<BoundedResponseBody> {
  if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
    throw new RangeError("readBoundedResponseBody: maxBytes must be a non-negative safe integer.");
  }
  const fallback = async (): Promise<BoundedResponseBody> => {
    const text = await r.text();
    const encoded = new TextEncoder().encode(text);
    if (encoded.byteLength <= maxBytes) return { text, truncated: false };
    return {
      text: new TextDecoder().decode(encoded.subarray(0, maxBytes)),
      truncated: true,
    };
  };
  const body = r.body;
  if (!body || typeof body.getReader !== "function") return fallback();
  let reader: ReadableStreamDefaultReader<Uint8Array>;
  try {
    reader = body.getReader();
  } catch {
    return fallback();
  }
  const chunks: Uint8Array[] = [];
  let total = 0;
  let truncated = false;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (total + value.byteLength > maxBytes) {
        const remaining = maxBytes - total;
        if (remaining > 0) {
          chunks.push(value.subarray(0, remaining));
          total += remaining;
        }
        truncated = true;
        break;
      }
      chunks.push(value);
      total += value.byteLength;
    }
  } catch {
    truncated = true;
  } finally {
    if (truncated) {
      await reader.cancel().catch(() => {});
    } else {
      reader.releaseLock();
    }
  }
  const bytes = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return { text: new TextDecoder().decode(bytes), truncated };
}

/** Shared API error text (`error` + optional `detail`/`Detail`). */
export async function parseApiErrorMessage(r: Response): Promise<string> {
  return (await parseApiError(r)).message;
}

export async function parseApiError(r: Response): Promise<ParsedApiError> {
  const text = await readBoundedErrorBody(r);
  let data: unknown = {};
  if (text.length > 0) {
    try {
      data = JSON.parse(text);
    } catch {
      data = {};
    }
  }
  return parseApiErrorBody(data, r.status);
}

export async function throwApiRequestError(r: Response): Promise<never> {
  const { message, code } = await parseApiError(r);
  throw new ApiRequestError(r.status, message, code);
}
