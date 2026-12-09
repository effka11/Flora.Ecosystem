import { beforeEach, describe, expect, it } from "vitest";

import {
  clearV2OwnPlaintexts,
  FSCP_V2_OWN_PLAINTEXT_LIMIT,
  FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS,
  readV2OwnPlaintext,
  recordV2OwnPlaintext,
  v2OwnPlaintextToMessage,
  type V2OwnPlaintextRecord,
} from "./v2_own_plaintext";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OTHER_OWNER = "22222222-2222-4222-8222-222222222222";
const CREATED_AT = "2026-12-09T10:00:00.000Z";
const LATER_AT = "2026-12-09T10:05:00.000Z";

const WIRE_PREFIX = FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS;
const WIRE_FILL = WIRE_PREFIX - "fscp2:".length;

function wire(tail: string): string {
  return `fscp2:${tail}`;
}

/** Wires that agree on the first 96 characters and differ only after the index prefix. */
function collidingWire(tail: string): string {
  return `fscp2:${"A".repeat(WIRE_FILL)}${tail}`;
}

function createdAtOf(index: number): string {
  return `2026-12-09T10:00:00.${String(index).padStart(3, "0")}Z`;
}

function record(
  ownerUserUuid: string,
  messageUuid: string,
  text: string,
  createdAt: string,
  wireValue: string,
): void {
  recordV2OwnPlaintext(ownerUserUuid, { messageUuid, wire: wireValue, text, createdAt });
}

describe("v2 own plaintext cache", () => {
  beforeEach(() => {
    clearV2OwnPlaintexts();
  });

  it("freezes the public limits", () => {
    expect(FSCP_V2_OWN_PLAINTEXT_LIMIT).toBe(256);
    expect(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS).toBe(96);
  });

  it("answers a uuid lookup and trims every recorded field", () => {
    recordV2OwnPlaintext(` ${OWNER} `, {
      messageUuid: "  row-1  ",
      wire: `  ${wire("Body1")} \r\n`,
      text: "  hello  ",
      createdAt: ` ${CREATED_AT} `,
    });

    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-1" })).toEqual({
      messageUuid: "row-1",
      wirePrefix: wire("Body1").slice(0, WIRE_PREFIX),
      text: "hello",
      createdAt: CREATED_AT,
    });
  });

  it("compares the owner and the message uuid case-insensitively", () => {
    record(OWNER, "row-1", "hello", CREATED_AT, wire("Body1"));

    const expected = readV2OwnPlaintext(OWNER, { messageUuid: "row-1" });

    expect(readV2OwnPlaintext(`  ${OWNER.toUpperCase()}  `, { messageUuid: " ROW-1 " })).toEqual(
      expected,
    );
  });

  it("answers a wire lookup by the 96-character prefix", () => {
    const longWire = wire("A".repeat(120));
    record(OWNER, "row-1", "hello", CREATED_AT, longWire);

    const expected: V2OwnPlaintextRecord = {
      messageUuid: "row-1",
      wirePrefix: longWire.slice(0, WIRE_PREFIX),
      text: "hello",
      createdAt: CREATED_AT,
    };

    expect(readV2OwnPlaintext(OWNER, { wire: longWire })).toEqual(expected);
    expect(readV2OwnPlaintext(OWNER, { wire: `  ${longWire}  ` })).toEqual(expected);
    // Same index prefix, different tail: the wire lookup still answers this record.
    expect(readV2OwnPlaintext(OWNER, { wire: `${longWire.slice(0, WIRE_PREFIX)}OTHER` })).toEqual(
      expected,
    );
  });

  it("picks the newest record among the prefix hits", () => {
    record(OWNER, "row-a", "old", CREATED_AT, collidingWire("1"));
    record(OWNER, "row-b", "new", LATER_AT, collidingWire("2"));
    record(OWNER, "row-c", "newer uuid", LATER_AT, collidingWire("3"));

    expect(readV2OwnPlaintext(OWNER, { wire: collidingWire("probe") })?.messageUuid).toBe(
      "row-c",
    );
    expect(readV2OwnPlaintext(OWNER, { wire: collidingWire("probe") })?.text).toBe("newer uuid");
  });

  it("replaces the record of the same owner and messageUuid", () => {
    record(OWNER, "row-1", "first", CREATED_AT, wire("Body1"));
    record(OWNER, "row-1", "second", LATER_AT, wire("Body2"));

    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-1" })).toMatchObject({
      text: "second",
      createdAt: LATER_AT,
      wirePrefix: wire("Body2"),
    });
    expect(readV2OwnPlaintext(OWNER, { wire: wire("Body1") })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { wire: wire("Body2") })).toMatchObject({
      text: "second",
    });
  });

  it("caps one owner at the limit and prunes the oldest records", () => {
    for (let index = 0; index < FSCP_V2_OWN_PLAINTEXT_LIMIT + 5; index += 1) {
      record(OWNER, `row-${index}`, `text ${index}`, createdAtOf(index), wire(`w-${index}`));
    }

    for (let index = 0; index < 5; index += 1) {
      expect(readV2OwnPlaintext(OWNER, { messageUuid: `row-${index}` })).toBeNull();
    }
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-5" })).not.toBeNull();
    expect(
      readV2OwnPlaintext(OWNER, {
        messageUuid: `row-${FSCP_V2_OWN_PLAINTEXT_LIMIT + 4}`,
      }),
    ).not.toBeNull();
  });

  it("prunes the smallest messageUuid when createdAt ties", () => {
    for (let index = 0; index < FSCP_V2_OWN_PLAINTEXT_LIMIT; index += 1) {
      record(OWNER, `m${String(index).padStart(3, "0")}`, `text ${index}`, CREATED_AT, wire(`w-${index}`));
    }
    record(OWNER, "m999", "last", CREATED_AT, wire("w-last"));

    expect(readV2OwnPlaintext(OWNER, { messageUuid: "m000" })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "m001" })).not.toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "m999" })).not.toBeNull();
  });

  it("never reads a record across owners", () => {
    record(OWNER, "row-1", "mine", CREATED_AT, wire("Body1"));
    record(OTHER_OWNER, "row-1", "theirs", CREATED_AT, wire("Body1"));

    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-1" })?.text).toBe("mine");
    expect(readV2OwnPlaintext(OTHER_OWNER, { messageUuid: "row-1" })?.text).toBe("theirs");
    expect(readV2OwnPlaintext(OWNER, { wire: wire("Body1") })?.text).toBe("mine");
    expect(readV2OwnPlaintext(OTHER_OWNER, { wire: wire("Body1") })?.text).toBe("theirs");

    clearV2OwnPlaintexts(OWNER);

    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-1" })).toBeNull();
    expect(readV2OwnPlaintext(OTHER_OWNER, { messageUuid: "row-1" })?.text).toBe("theirs");
  });

  it("ignores a record with a blank owner, id, text, createdAt or wire", () => {
    record("   ", "row-1", "hello", CREATED_AT, wire("Body1"));
    record(OWNER, "   ", "hello", CREATED_AT, wire("Body2"));
    record(OWNER, "row-3", "   ", CREATED_AT, wire("Body3"));
    record(OWNER, "row-4", "hello", "   ", wire("Body4"));
    record(OWNER, "row-5", "hello", CREATED_AT, "   ");

    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-1" })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-3" })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-3", wire: wire("Body3") })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-4" })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-5", wire: wire("Body5") })).toBeNull();
    expect(readV2OwnPlaintext("", { messageUuid: "row-1" })).toBeNull();
  });

  it("answers null for an empty query", () => {
    record(OWNER, "row-1", "hello", CREATED_AT, wire("Body1"));

    expect(readV2OwnPlaintext(OWNER, {})).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "   " })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { wire: "   " })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "   ", wire: "  " })).toBeNull();
  });

  it("clears one owner or every owner", () => {
    record(OWNER, "row-1", "mine", CREATED_AT, wire("Body1"));
    record(OTHER_OWNER, "row-2", "theirs", CREATED_AT, wire("Body2"));

    clearV2OwnPlaintexts(` ${OTHER_OWNER} `);

    expect(readV2OwnPlaintext(OTHER_OWNER, { messageUuid: "row-2" })).toBeNull();
    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-1" })).not.toBeNull();

    clearV2OwnPlaintexts();

    expect(readV2OwnPlaintext(OWNER, { messageUuid: "row-1" })).toBeNull();
    expect(readV2OwnPlaintext(OTHER_OWNER, { messageUuid: "row-2" })).toBeNull();
  });

  it("converts a record to exactly one text block", () => {
    record(OWNER, "row-1", "hello", CREATED_AT, wire("Body1"));
    const stored = readV2OwnPlaintext(OWNER, { messageUuid: "row-1" });
    if (stored === null) {
      throw new Error("expected the recorded own plaintext");
    }

    expect(v2OwnPlaintextToMessage(stored)).toEqual({
      type: "blocks",
      version: 1,
      blocks: [{ kind: "text", body: "hello" }],
      clientCreatedAt: CREATED_AT,
    });
  });
});
