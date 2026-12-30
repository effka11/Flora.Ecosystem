import { describe, expect, it } from "vitest";

import { FSCP_DECRYPT_ERROR_TEXT } from "./decrypt_text";
import { FSCP_V2_DECRYPT_ERROR_TEXT } from "./v2_receive";

describe("FSCP_DECRYPT_ERROR_TEXT", () => {
  it("is the exact canonical decrypt-failure text", () => {
    expect(FSCP_DECRYPT_ERROR_TEXT).toBe("Не удалось расшифровать");
  });

  it("has no brackets, no period and no surrounding whitespace", () => {
    expect(FSCP_DECRYPT_ERROR_TEXT.startsWith("[")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT.endsWith("]")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT.endsWith(".")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT).toBe(FSCP_DECRYPT_ERROR_TEXT.trim());
  });

  it("is the same value as FSCP_V2_DECRYPT_ERROR_TEXT", () => {
    expect(FSCP_V2_DECRYPT_ERROR_TEXT).toBe(FSCP_DECRYPT_ERROR_TEXT);
  });
});
