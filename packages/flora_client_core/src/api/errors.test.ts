import { describe, expect, it } from "vitest";
import {
  ApiRequestError,
  MAX_API_ERROR_BODY_CHARS,
  MAX_API_ERROR_CODE_CHARS,
  MAX_API_ERROR_TEXT_CHARS,
  elideErrorText,
  parseApiError,
  parseApiErrorBody,
  readBoundedErrorBody,
  readBoundedErrorText,
  readBoundedResponseBody,
} from "./errors.js";

describe("parseApiErrorBody", () => {
  it("extracts message and stable code", () => {
    const parsed = parseApiErrorBody(
      { error: "Неверный код.", code: "auth.password_reset.invalid_code" },
      401,
    );
    expect(parsed.message).toBe("Неверный код.");
    expect(parsed.code).toBe("auth.password_reset.invalid_code");
  });

  it("accepts PascalCase Code", () => {
    const parsed = parseApiErrorBody({ Error: "x", Code: "auth.password_reset.expired" }, 401);
    expect(parsed.message).toBe("x");
    expect(parsed.code).toBe("auth.password_reset.expired");
  });

  it("omits code when absent", () => {
    const parsed = parseApiErrorBody({ error: "boom" }, 500);
    expect(parsed.message).toBe("boom");
    expect(parsed.code).toBeUndefined();
  });

  it("elides server error and detail text to the bound", () => {
    const longError = "e".repeat(5_000);
    const longDetail = "d".repeat(5_000);
    const parsed = parseApiErrorBody({ error: longError, detail: longDetail }, 500);
    const elided = "e".repeat(MAX_API_ERROR_TEXT_CHARS - 1) + "…";
    expect(parsed.message).toContain(elided);
    expect(parsed.message).toContain("d".repeat(MAX_API_ERROR_TEXT_CHARS - 1) + "…");
    expect(parsed.message.length).toBeLessThanOrEqual(MAX_API_ERROR_TEXT_CHARS * 2 + 3);
    expect(parseApiErrorBody({ error: longError }, 500).message).toBe(elided);
    expect(parseApiErrorBody({ detail: longDetail }, 500).message).toBe(
      `Ошибка 500 (${("d".repeat(MAX_API_ERROR_TEXT_CHARS - 1) + "…")})`,
    );
  });

  it("drops an oversized code and keeps a code within the bound", () => {
    const kept = "c".repeat(MAX_API_ERROR_CODE_CHARS);
    expect(parseApiErrorBody({ error: "x", code: kept }, 400).code).toBe(kept);
    expect(
      parseApiErrorBody({ error: "x", code: "c".repeat(MAX_API_ERROR_CODE_CHARS + 1) }, 400)
        .code,
    ).toBeUndefined();
  });

  it("elides by code points without splitting a surrogate pair", () => {
    const emoji = "🙂";
    expect(elideErrorText(emoji.repeat(4), 5)).toBe(`${emoji.repeat(4)}`);
    expect(elideErrorText(emoji.repeat(6), 5)).toBe(`${emoji.repeat(4)}…`);
    expect(elideErrorText("abcdef", 0)).toBe("");
  });
});

describe("bounded error bodies", () => {
  it("returns a small raw body unchanged", async () => {
    const r = new Response("boom", { status: 500 });
    await expect(readBoundedErrorText(r)).resolves.toBe("boom");
  });

  it("stops reading an oversized streamed body at the bound and cancels it", async () => {
    let cancelled = false;
    let pulls = 0;
    const chunk = new TextEncoder().encode("a".repeat(4000));
    const stream = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulls += 1;
        if (pulls > 100) {
          controller.close();
          return;
        }
        controller.enqueue(chunk);
      },
      cancel() {
        cancelled = true;
      },
    });
    const text = await readBoundedErrorBody(new Response(stream, { status: 502 }));
    expect(text.length).toBeLessThanOrEqual(MAX_API_ERROR_BODY_CHARS);
    expect(text.endsWith("…")).toBe(true);
    expect(cancelled).toBe(true);
    expect(pulls).toBeLessThan(100);
  });

  it("parses a JSON error body and refuses to surface an oversized one", async () => {
    const small = await parseApiError(
      new Response(JSON.stringify({ error: "Ошибка", code: "x.y", detail: "z" }), {
        status: 400,
      }),
    );
    expect(small).toEqual({ message: "Ошибка (z)", code: "x.y" });

    const huge = await parseApiError(
      new Response(JSON.stringify({ error: "e".repeat(20_000), code: "x.y" }), { status: 500 }),
    );
    expect(huge.message).toBe("Ошибка 500");
    expect(huge.message.length).toBeLessThanOrEqual(MAX_API_ERROR_TEXT_CHARS);
  });
});

describe("bounded success response bodies", () => {
  it("returns a small body unchanged and accepts one at the exact byte bound", async () => {
    await expect(readBoundedResponseBody(new Response("{\"ok\":true}"), 11)).resolves.toEqual({
      text: "{\"ok\":true}",
      truncated: false,
    });
    await expect(readBoundedResponseBody(new Response("abc"), 3)).resolves.toEqual({
      text: "abc",
      truncated: false,
    });
  });

  it("stops at the byte bound, cancels the stream and reports truncation", async () => {
    let cancelled = false;
    let pulls = 0;
    const chunk = new TextEncoder().encode("aaaa");
    const stream = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulls += 1;
        if (pulls > 50) {
          controller.close();
          return;
        }
        controller.enqueue(chunk);
      },
      cancel() {
        cancelled = true;
      },
    });
    const result = await readBoundedResponseBody(new Response(stream), 10);
    expect(result).toEqual({ text: "aaaaaaaaaa", truncated: true });
    expect(cancelled).toBe(true);
    expect(pulls).toBe(3);
  });

  it("falls back to text() for a response without a readable stream", async () => {
    const fallback = { body: null, text: async () => "abcdefghij" } as unknown as Response;
    await expect(readBoundedResponseBody(fallback, 4)).resolves.toEqual({
      text: "abcd",
      truncated: true,
    });
    await expect(readBoundedResponseBody(fallback, 10)).resolves.toEqual({
      text: "abcdefghij",
      truncated: false,
    });
  });

  it("treats a broken body stream as truncated", async () => {
    let pulls = 0;
    const chunk = new TextEncoder().encode("data");
    const stream = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulls += 1;
        if (pulls === 1) {
          controller.enqueue(chunk);
          return;
        }
        controller.error(new Error("stream broke"));
      },
    });
    await expect(readBoundedResponseBody(new Response(stream), 100)).resolves.toEqual({
      text: "data",
      truncated: true,
    });
  });

  it("accepts an empty body at the zero bound and rejects any byte after it", async () => {
    await expect(readBoundedResponseBody(new Response(null), 0)).resolves.toEqual({
      text: "",
      truncated: false,
    });
    await expect(readBoundedResponseBody(new Response("abc"), 0)).resolves.toEqual({
      text: "",
      truncated: true,
    });
  });

  it("rejects an invalid byte bound", async () => {
    await expect(readBoundedResponseBody(new Response("x"), -1)).rejects.toBeInstanceOf(
      RangeError,
    );
    await expect(readBoundedResponseBody(new Response("x"), 1.5)).rejects.toBeInstanceOf(
      RangeError,
    );
  });
});

describe("ApiRequestError", () => {
  it("stores optional code", () => {
    const err = new ApiRequestError(429, "too many", "auth.password_reset.rate_limited");
    expect(err.status).toBe(429);
    expect(err.message).toBe("too many");
    expect(err.code).toBe("auth.password_reset.rate_limited");
  });
});
