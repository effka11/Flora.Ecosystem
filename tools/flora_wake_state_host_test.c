/*
 * Host test for the pure wake-subscription slot (`flora_wake_state.h`).
 *
 * Run with `node tools/flora_wake_state_host_test.mjs` (compiles this file with
 * the host C compiler). Covers the U8-007 JNI invariants without an Android
 * runtime: stale/foreign ids never release a live subscription, a non-OK Rust
 * status never releases, a retired wake state never delivers again.
 */
#include <stdint.h>
#include <stdio.h>

#include "flora_wake_state.h"

static int g_failures = 0;

#define EXPECT(condition, label)                                  \
  do {                                                            \
    if (!(condition)) {                                           \
      fprintf(stderr, "FAIL: %s (line %d)\n", (label), __LINE__); \
      g_failures += 1;                                            \
    }                                                             \
  } while (0)

static int fake_wake_a;
static int fake_wake_b;

int main(void) {
  flora_wake_slot slot = {NULL, 0};
  void *previous = NULL;
  uint64_t previous_id = 0;

  /* A stale or foreign unsubscribe must never drop a live subscription. */
  flora_wake_slot_install(&slot, &fake_wake_a, 7, &previous, &previous_id);
  EXPECT(previous == NULL && previous_id == 0, "first install has no previous pair");
  EXPECT(flora_wake_slot_is_current(&slot, &fake_wake_a), "current wake state delivers");
  EXPECT(!flora_wake_slot_is_current(&slot, &fake_wake_b), "foreign wake state does not deliver");
  EXPECT(!flora_wake_slot_is_current(&slot, NULL), "NULL wake state does not deliver");
  EXPECT(!flora_wake_slot_should_release(&slot, 7, 0), "failed Rust unsubscribe never releases");
  EXPECT(!flora_wake_slot_should_release(&slot, 8, 1), "stale id never releases");
  EXPECT(!flora_wake_slot_should_release(&slot, 0, 1), "zero id never releases");
  EXPECT(flora_wake_slot_release(&slot, 8) == NULL, "release with a foreign id returns NULL");
  EXPECT(slot.wake == &fake_wake_a && slot.subscription_id == 7, "slot survives foreign release");
  EXPECT(flora_wake_slot_should_release(&slot, 7, 1), "matching OK unsubscribe may release");
  EXPECT(flora_wake_slot_release(&slot, 7) == &fake_wake_a, "matching release returns the state");
  EXPECT(slot.wake == NULL && slot.subscription_id == 0, "released slot is empty");
  EXPECT(flora_wake_slot_release(&slot, 7) == NULL, "double release is a no-op");

  /* Installing a new subscription returns the previous pair for retirement. */
  flora_wake_slot_install(&slot, &fake_wake_a, 11, &previous, &previous_id);
  flora_wake_slot_install(&slot, &fake_wake_b, 12, &previous, &previous_id);
  EXPECT(previous == &fake_wake_a && previous_id == 11, "second install returns the retired pair");
  EXPECT(slot.wake == &fake_wake_b && slot.subscription_id == 12, "slot holds the new pair");
  EXPECT(!flora_wake_slot_is_current(&slot, &fake_wake_a),
         "retired wake state never re-enters Kotlin");
  EXPECT(!flora_wake_slot_should_release(&slot, 11, 1), "retired id cannot release the new slot");
  EXPECT(flora_wake_slot_release(&slot, 11) == NULL, "retired id releases nothing");
  EXPECT(slot.wake == &fake_wake_b, "new slot survives a retired-id release");

  if (g_failures != 0) {
    fprintf(stderr, "flora_wake_state_host_test: %d failure(s)\n", g_failures);
    return 1;
  }
  printf("flora_wake_state_host_test: ok\n");
  return 0;
}
