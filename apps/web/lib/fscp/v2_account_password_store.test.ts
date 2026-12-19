import assert from "node:assert/strict";
import test from "node:test";
import {
  clearAllV2AccountPasswords,
  clearV2AccountPassword,
  peekV2AccountPassword,
  setV2AccountPassword,
} from "./v2_account_password_store.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const TTL_MS = 5 * 60 * 1000;

test("stores the password per normalized owner and returns it trimmed-owner aware", () => {
  clearAllV2AccountPasswords();
  try {
    setV2AccountPassword(`  ${OWNER.toUpperCase()}  `, " secret password ");
    assert.equal(peekV2AccountPassword(OWNER), " secret password ");
    assert.equal(peekV2AccountPassword(` ${OWNER.toUpperCase()} `), " secret password ");
    assert.equal(peekV2AccountPassword("22222222-2222-4222-8222-222222222222"), null);
  } finally {
    clearAllV2AccountPasswords();
  }
});

test("blank owner is ignored and blank password clears the stored value", () => {
  clearAllV2AccountPasswords();
  try {
    setV2AccountPassword("   ", "secret");
    assert.equal(peekV2AccountPassword("   "), null);

    setV2AccountPassword(OWNER, "secret");
    assert.equal(peekV2AccountPassword(OWNER), "secret");
    setV2AccountPassword(OWNER, "   ");
    assert.equal(peekV2AccountPassword(OWNER), null);
  } finally {
    clearAllV2AccountPasswords();
  }
});

test("clear removes one owner and clearAll removes every owner", () => {
  clearAllV2AccountPasswords();
  const other = "22222222-2222-4222-8222-222222222222";
  try {
    setV2AccountPassword(OWNER, "first");
    setV2AccountPassword(other, "second");
    clearV2AccountPassword(` ${OWNER.toUpperCase()} `);
    assert.equal(peekV2AccountPassword(OWNER), null);
    assert.equal(peekV2AccountPassword(other), "second");

    clearAllV2AccountPasswords();
    assert.equal(peekV2AccountPassword(other), null);
  } finally {
    clearAllV2AccountPasswords();
  }
});

test("the password expires after five minutes", () => {
  const originalNow = Date.now;
  let now = 1_000_000;
  Date.now = () => now;
  try {
    clearAllV2AccountPasswords();
    setV2AccountPassword(OWNER, "secret");
    now += TTL_MS - 1;
    assert.equal(peekV2AccountPassword(OWNER), "secret");
    now += 1;
    assert.equal(peekV2AccountPassword(OWNER), null);

    setV2AccountPassword(OWNER, "fresh");
    assert.equal(peekV2AccountPassword(OWNER), "fresh");
  } finally {
    Date.now = originalNow;
    clearAllV2AccountPasswords();
  }
});
