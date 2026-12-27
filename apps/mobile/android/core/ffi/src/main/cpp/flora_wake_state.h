/*
 * flora_wake_state.h — pure wake-subscription slot shared by the JNI shim
 * (`flora_client_ffi_jni.c`) and the host test
 * (`tools/flora_wake_state_host_test.c`, run via `tools/flora_wake_state_host_test.mjs`).
 *
 * The shim owns exactly one live Rust wake subscription per process. The slot is
 * mutated under `g_wake_lock` by JNI methods and read by the Rust wake thread;
 * moving the transitions into these pure functions lets the host test exercise
 * the U8-007 invariants without an Android runtime:
 *   - only the current wake state may re-enter Kotlin,
 *   - a failed or foreign unsubscribe never releases a live subscription,
 *   - installing a new subscription returns the pair that must be retired.
 */
#ifndef FLORA_WAKE_STATE_H
#define FLORA_WAKE_STATE_H

#include <stdint.h>

typedef struct flora_wake_slot {
  void *wake;
  uint64_t subscription_id;
} flora_wake_slot;

/* Installs a new live subscription and returns the retired pair (NULL/0 when none). */
static inline void flora_wake_slot_install(flora_wake_slot *slot,
                                           void *wake,
                                           uint64_t subscription_id,
                                           void **previous_wake,
                                           uint64_t *previous_subscription_id) {
  *previous_wake = slot->wake;
  *previous_subscription_id = slot->subscription_id;
  slot->wake = wake;
  slot->subscription_id = subscription_id;
}

/* True only while `wake` is the live subscription the Rust callback refers to. */
static inline int flora_wake_slot_is_current(const flora_wake_slot *slot, const void *wake) {
  return wake != NULL && slot->wake == wake;
}

/* A successful Rust unsubscribe may release the slot only for its current id. */
static inline int flora_wake_slot_should_release(const flora_wake_slot *slot,
                                                 uint64_t subscription_id,
                                                 int rust_ok) {
  return rust_ok && subscription_id > 0 && slot->wake != NULL &&
         slot->subscription_id == subscription_id;
}

/* Detaches and returns the state for `subscription_id`; any other id returns NULL. */
static inline void *flora_wake_slot_release(flora_wake_slot *slot, uint64_t subscription_id) {
  void *released = NULL;
  if (slot->wake != NULL && slot->subscription_id == subscription_id) {
    released = slot->wake;
    slot->wake = NULL;
    slot->subscription_id = 0;
  }
  return released;
}

#endif
