import assert from "node:assert/strict";
import test from "node:test";
import {
  fetchGroupRecipientRefs,
  type GroupRecipientKeyLookup,
} from "./group_recipient_refs.js";

const SENDER = "11111111-1111-4111-8111-111111111111";
const MEMBER_A = "22222222-2222-4222-8222-222222222222";
const MEMBER_B = "33333333-3333-4333-8333-333333333333";
const KEY_A = "AbC-_dEf0123456789";
const KEY_B = "zYx_wVu9876543210";

function keyLookup(
  keys: Readonly<Record<string, string>>,
  calls: string[] = [],
): GroupRecipientKeyLookup {
  return async (userUuid: string) => {
    calls.push(userUuid);
    return { publicKeyBase64: keys[userUuid] ?? "" };
  };
}

test("fetchGroupRecipientRefs drops the sender and collapses duplicates", async () => {
  const calls: string[] = [];
  const refs = await fetchGroupRecipientRefs(
    [MEMBER_A, ` ${SENDER.toUpperCase()} `, MEMBER_B, ` ${MEMBER_A.toUpperCase()} `, "  "],
    ` ${SENDER.toUpperCase()} `,
    keyLookup({ [MEMBER_A]: KEY_A, [MEMBER_B]: KEY_B }, calls),
  );

  assert.deepEqual(refs, [
    { userUuid: MEMBER_A, agreementPublicKeyBase64Url: KEY_A },
    { userUuid: MEMBER_B, agreementPublicKeyBase64Url: KEY_B },
  ]);
  // One lookup per unique recipient: the sender and the repeated member never reach the network.
  assert.deepEqual(calls, [MEMBER_A, MEMBER_B]);
});

test("fetchGroupRecipientRefs keeps the published base64url key unchanged", async () => {
  const refs = await fetchGroupRecipientRefs(
    [MEMBER_A],
    SENDER,
    keyLookup({ [MEMBER_A]: ` ${KEY_A} ` }),
  );

  assert.equal(refs[0]?.agreementPublicKeyBase64Url, KEY_A);
  assert.equal(refs[0]?.userUuid, MEMBER_A);
});

test("fetchGroupRecipientRefs rejects a member without a published key", async () => {
  await assert.rejects(
    () => fetchGroupRecipientRefs([MEMBER_A], SENDER, keyLookup({ [MEMBER_A]: "  " })),
    /ключа шифрования/,
  );
});
