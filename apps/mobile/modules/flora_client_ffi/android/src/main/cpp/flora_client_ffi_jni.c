/*
 * flora_client_ffi_jni.c — JNI shim of the flora-client-ffi C ABI (W9a).
 *
 * The Rust crate exports plain C symbols (`flora_ffi_*`) and Kotlin cannot declare C function
 * pointers, so this shim:
 *   - binds the methods of `expo.modules.floraclientffi.FloraClientFfiNative` with
 *     RegisterNatives (the Kotlin names mirror the ABI verbatim),
 *   - forwards them to `libflora_client_ffi.so`, resolved with dlopen/dlsym so the module still
 *     builds before the Rust library is cross-built and reports a clear error at runtime,
 *   - owns the single wake-callback trampoline that re-enters Kotlin on the Rust wake thread,
 *   - bridges the host-sealed v2 state callbacks into Kotlin on any Rust worker thread.
 *
 * Contract: documents/security/ffi_abi.md §1–§2. The shim adds no policy: kinds, payloads, the
 * event queue and every status code stay owned by the Rust core.
 */
#include <jni.h>
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "flora_client_ffi.h"

#define FLORA_FFI_NATIVE_CLASS "expo/modules/floraclientffi/FloraClientFfiNative"
#define FLORA_FFI_LIBRARY "libflora_client_ffi.so"
#define FLORA_FFI_POLL_REPORT_SIZE 2

typedef struct flora_ffi_symbols {
  uint32_t (*abi_version)(void);
  uint64_t (*subscribe)(uint32_t kind_mask, flora_ffi_callback callback, void *user_data);
  int32_t (*unsubscribe)(uint64_t id);
  int32_t (*poll_events)(uint8_t *buffer, size_t capacity, size_t *out_written);
  int32_t (*command)(uint32_t kind, uint64_t request_id, const uint8_t *payload, size_t len);
  int32_t (*cancel)(uint64_t request_id);
  int32_t (*set_state_host)(const flora_ffi_state_host *host);
  int32_t (*set_state_dir)(const uint8_t *path, size_t len);
} flora_ffi_symbols;

typedef struct flora_wake_state {
  JavaVM *vm;
  jobject target;
  jmethodID on_wake;
} flora_wake_state;

typedef struct flora_jni_thread {
  JNIEnv *env;
  int attached;
} flora_jni_thread;

static flora_ffi_symbols g_symbols;
static int g_symbols_ready = 0;
static char g_load_error[256];

static pthread_mutex_t g_symbols_lock = PTHREAD_MUTEX_INITIALIZER;

/* One live subscription per process: the module subscribes once and unsubscribes on destroy. */
static flora_wake_state *g_wake = NULL;
static pthread_mutex_t g_wake_lock = PTHREAD_MUTEX_INITIALIZER;

static jmethodID g_on_wake = NULL;

/* Host-sealed v2 state bridge: the Rust core calls seal/unseal on its worker thread. */
static JavaVM *g_vm = NULL;
static pthread_mutex_t g_state_lock = PTHREAD_MUTEX_INITIALIZER;
static jobject g_state_instance = NULL;
static jmethodID g_state_seal = NULL;
static jmethodID g_state_unseal = NULL;

static void flora_throw(JNIEnv *env, const char *class_name, const char *message) {
  jclass clazz = (*env)->FindClass(env, class_name);
  if (clazz != NULL) {
    (*env)->ThrowNew(env, clazz, message);
    (*env)->DeleteLocalRef(env, clazz);
  }
}

static void flora_throw_illegal_state(JNIEnv *env, const char *message) {
  flora_throw(env, "java/lang/IllegalStateException", message);
}

/* POSIX allows storing dlsym's void* into a function pointer object; the compiler pattern below
 * avoids an incompatible-pointer cast warning. */
#define FLORA_FFI_RESOLVE(field, symbol_name)                                         \
  do {                                                                                \
    *(void **)(&g_symbols.field) = dlsym(library, symbol_name);                       \
    if (g_symbols.field == NULL) {                                                    \
      snprintf(g_load_error, sizeof(g_load_error), "flora-client-ffi: %s is missing", \
               symbol_name);                                                          \
      return 0;                                                                       \
    }                                                                                 \
  } while (0)

static int flora_ffi_load(void) {
  void *library = dlopen(FLORA_FFI_LIBRARY, RTLD_NOW | RTLD_LOCAL);
  if (library == NULL) {
    const char *reason = dlerror();
    snprintf(g_load_error, sizeof(g_load_error), "flora-client-ffi: %s",
             reason != NULL ? reason : FLORA_FFI_LIBRARY " could not be loaded");
    return 0;
  }
  FLORA_FFI_RESOLVE(abi_version, "flora_ffi_abi_version");
  FLORA_FFI_RESOLVE(subscribe, "flora_ffi_subscribe");
  FLORA_FFI_RESOLVE(unsubscribe, "flora_ffi_unsubscribe");
  FLORA_FFI_RESOLVE(poll_events, "flora_ffi_poll_events");
  FLORA_FFI_RESOLVE(command, "flora_ffi_command");
  FLORA_FFI_RESOLVE(cancel, "flora_ffi_cancel");
  /* Optional: an older library without durable state keeps working in memory only. */
  *(void **)(&g_symbols.set_state_host) = dlsym(library, "flora_ffi_set_state_host");
  *(void **)(&g_symbols.set_state_dir) = dlsym(library, "flora_ffi_set_state_dir");
  return 1;
}

static const flora_ffi_symbols *flora_symbols(JNIEnv *env) {
  char message[512] = {0};
  int ready = 0;

  pthread_mutex_lock(&g_symbols_lock);
  if (!g_symbols_ready) {
    g_symbols_ready = flora_ffi_load();
  }
  ready = g_symbols_ready;
  if (!ready) {
    snprintf(message, sizeof(message), "%s", g_load_error);
  }
  pthread_mutex_unlock(&g_symbols_lock);

  if (!ready) {
    flora_throw_illegal_state(env, message);
    return NULL;
  }
  return &g_symbols;
}

/* Runs on the Rust wake thread (`ffi_abi.md` §1: the callback carries no payload). */
static void flora_ffi_wake(void *user_data) {
  flora_wake_state *wake = (flora_wake_state *)user_data;
  JNIEnv *env = NULL;

  pthread_mutex_lock(&g_wake_lock);
  if (g_wake == wake &&
      (*wake->vm)->AttachCurrentThreadAsDaemon(wake->vm, &env, NULL) == JNI_OK) {
    (*env)->CallVoidMethod(env, wake->target, wake->on_wake);
    /* A Kotlin exception must not unwind through Rust; the queue still holds the events. */
    if ((*env)->ExceptionCheck(env)) {
      (*env)->ExceptionClear(env);
    }
  }
  pthread_mutex_unlock(&g_wake_lock);
}

static jint JNICALL flora_native_abi_version(JNIEnv *env, jobject self) {
  const flora_ffi_symbols *symbols = flora_symbols(env);
  (void)self;
  if (symbols == NULL) {
    return -1;
  }
  return (jint)symbols->abi_version();
}

static jlong JNICALL flora_native_subscribe(JNIEnv *env, jobject self, jint kind_mask) {
  const flora_ffi_symbols *symbols = flora_symbols(env);
  flora_wake_state *wake = NULL;
  flora_wake_state *previous = NULL;
  uint64_t id = 0;

  if (symbols == NULL) {
    return 0;
  }
  if (g_on_wake == NULL) {
    flora_throw_illegal_state(env, "flora-client-ffi: onFfiWake is not registered");
    return 0;
  }
  wake = (flora_wake_state *)calloc(1, sizeof(flora_wake_state));
  if (wake == NULL) {
    flora_throw(env, "java/lang/OutOfMemoryError", "flora-client-ffi: wake state allocation failed");
    return 0;
  }
  if ((*env)->GetJavaVM(env, &wake->vm) != JNI_OK) {
    free(wake);
    flora_throw_illegal_state(env, "flora-client-ffi: the Java VM handle is unavailable");
    return 0;
  }
  wake->target = (*env)->NewGlobalRef(env, self);
  wake->on_wake = g_on_wake;
  if (wake->target == NULL) {
    free(wake);
    flora_throw(env, "java/lang/OutOfMemoryError", "flora-client-ffi: the module reference failed");
    return 0;
  }

  id = symbols->subscribe((uint32_t)kind_mask, flora_ffi_wake, wake);
  if (id == 0) {
    (*env)->DeleteGlobalRef(env, wake->target);
    free(wake);
    return 0;
  }

  pthread_mutex_lock(&g_wake_lock);
  previous = g_wake;
  g_wake = wake;
  pthread_mutex_unlock(&g_wake_lock);
  if (previous != NULL) {
    /* The previous Rust subscription keeps its callback, which now sees g_wake != itself and
     * returns without touching this released state. */
    (*env)->DeleteGlobalRef(env, previous->target);
    free(previous);
  }
  return (jlong)id;
}

static jint JNICALL flora_native_unsubscribe(JNIEnv *env, jobject self, jlong subscription_id) {
  const flora_ffi_symbols *symbols = flora_symbols(env);
  flora_wake_state *wake = NULL;
  int32_t status = 0;

  (void)self;
  if (symbols == NULL) {
    return FLORA_FFI_INVALID_ARGUMENT;
  }
  status = symbols->unsubscribe((uint64_t)subscription_id);

  pthread_mutex_lock(&g_wake_lock);
  wake = g_wake;
  g_wake = NULL;
  pthread_mutex_unlock(&g_wake_lock);
  if (wake != NULL) {
    (*env)->DeleteGlobalRef(env, wake->target);
    free(wake);
  }
  return (jint)status;
}

/*
 * `out` is a two-element long array: out[0] receives the ABI status, out[1] the written byte
 * count (or the required size on FFI_BUFFER_TOO_SMALL). The frames themselves come back as the
 * return value so Kotlin never sees a raw pointer.
 */
static jbyteArray JNICALL flora_native_poll_events(JNIEnv *env, jobject self, jint capacity,
                                                   jlongArray out) {
  const flora_ffi_symbols *symbols = flora_symbols(env);
  size_t requested = 0;
  size_t written = 0;
  uint8_t *buffer = NULL;
  int32_t status = 0;
  jlong report[FLORA_FFI_POLL_REPORT_SIZE] = {0, 0};
  jbyteArray frames = NULL;

  (void)self;
  if (symbols == NULL) {
    return NULL;
  }
  if (out == NULL || (*env)->GetArrayLength(env, out) < FLORA_FFI_POLL_REPORT_SIZE) {
    flora_throw(env, "java/lang/IllegalArgumentException",
                "flora-client-ffi: the poll report array must hold two entries");
    return NULL;
  }
  requested = capacity > 0 ? (size_t)capacity : 0;
  if (requested > 0) {
    buffer = (uint8_t *)malloc(requested);
    if (buffer == NULL) {
      flora_throw(env, "java/lang/OutOfMemoryError", "flora-client-ffi: poll buffer allocation failed");
      return NULL;
    }
  }

  status = symbols->poll_events(buffer, requested, &written);
  report[0] = (jlong)status;
  report[1] = (jlong)written;

  if (status == FLORA_FFI_OK && written > 0) {
    frames = (*env)->NewByteArray(env, (jsize)written);
    if (frames != NULL) {
      (*env)->SetByteArrayRegion(env, frames, 0, (jsize)written, (const jbyte *)buffer);
    }
  }
  free(buffer);
  (*env)->SetLongArrayRegion(env, out, 0, FLORA_FFI_POLL_REPORT_SIZE, report);
  return frames;
}

static jint JNICALL flora_native_command(JNIEnv *env, jobject self, jint kind, jlong request_id,
                                         jbyteArray payload) {
  const flora_ffi_symbols *symbols = flora_symbols(env);
  jsize length = 0;
  jbyte *bytes = NULL;
  int32_t status = 0;

  (void)self;
  if (symbols == NULL) {
    return FLORA_FFI_INVALID_ARGUMENT;
  }
  if (payload == NULL) {
    return (jint)symbols->command((uint32_t)kind, (uint64_t)request_id, NULL, 0);
  }
  length = (*env)->GetArrayLength(env, payload);
  if (length == 0) {
    return (jint)symbols->command((uint32_t)kind, (uint64_t)request_id, NULL, 0);
  }
  bytes = (*env)->GetByteArrayElements(env, payload, NULL);
  if (bytes == NULL) {
    flora_throw(env, "java/lang/OutOfMemoryError", "flora-client-ffi: command payload copy failed");
    return FLORA_FFI_INVALID_ARGUMENT;
  }
  status = symbols->command((uint32_t)kind, (uint64_t)request_id, (const uint8_t *)bytes,
                            (size_t)length);
  (*env)->ReleaseByteArrayElements(env, payload, bytes, JNI_ABORT);
  return (jint)status;
}

static jint JNICALL flora_native_cancel(JNIEnv *env, jobject self, jlong request_id) {
  const flora_ffi_symbols *symbols = flora_symbols(env);
  (void)self;
  if (symbols == NULL) {
    return FLORA_FFI_INVALID_ARGUMENT;
  }
  return (jint)symbols->cancel((uint64_t)request_id);
}

static int flora_attach_env(flora_jni_thread *thread) {
  thread->env = NULL;
  thread->attached = 0;
  if (g_vm == NULL) {
    return 0;
  }
  if ((*g_vm)->GetEnv(g_vm, (void **)&thread->env, JNI_VERSION_1_6) == JNI_OK) {
    return 1;
  }
  if ((*g_vm)->AttachCurrentThreadAsDaemon(g_vm, &thread->env, NULL) != JNI_OK) {
    thread->env = NULL;
    return 0;
  }
  thread->attached = 1;
  return 1;
}

static void flora_detach_env(flora_jni_thread *thread) {
  if (thread->attached && g_vm != NULL) {
    (*g_vm)->DetachCurrentThread(g_vm);
  }
  thread->env = NULL;
  thread->attached = 0;
}

static jbyteArray flora_bytes_to_array(JNIEnv *env, const uint8_t *bytes, size_t len) {
  jbyteArray array = NULL;

  if (len > (size_t)INT32_MAX) {
    return NULL;
  }
  array = (*env)->NewByteArray(env, (jsize)len);
  if (array == NULL) {
    if ((*env)->ExceptionCheck(env)) {
      (*env)->ExceptionClear(env);
    }
    return NULL;
  }
  if (len > 0 && bytes != NULL) {
    (*env)->SetByteArrayRegion(env, array, 0, (jsize)len, (const jbyte *)bytes);
    if ((*env)->ExceptionCheck(env)) {
      (*env)->ExceptionClear(env);
      (*env)->DeleteLocalRef(env, array);
      return NULL;
    }
  }
  return array;
}

/* Calls one Kotlin seal/unseal method and copies the result into a malloc'd host buffer. */
static int32_t flora_state_call(jmethodID method, const uint8_t *owner, size_t owner_len,
                                const uint8_t *input, size_t input_len, uint8_t **out,
                                size_t *out_len) {
  flora_jni_thread thread;
  JNIEnv *env = NULL;
  jobject target = NULL;
  jbyteArray owner_array = NULL;
  jbyteArray input_array = NULL;
  jbyteArray result = NULL;
  jsize result_len = 0;
  uint8_t *buffer = NULL;
  int32_t status = -1;

  if (out == NULL || out_len == NULL) {
    return -1;
  }
  *out = NULL;
  *out_len = 0;
  if (method == NULL || owner == NULL || owner_len == 0 || owner_len > (size_t)INT32_MAX ||
      input_len > (size_t)INT32_MAX || (input == NULL && input_len > 0)) {
    return -1;
  }
  pthread_mutex_lock(&g_state_lock);
  target = g_state_instance;
  pthread_mutex_unlock(&g_state_lock);
  if (target == NULL || !flora_attach_env(&thread)) {
    return -1;
  }
  env = thread.env;
  owner_array = flora_bytes_to_array(env, owner, owner_len);
  if (owner_array != NULL) {
    input_array = flora_bytes_to_array(env, input != NULL ? input : (const uint8_t *)"", input_len);
  }
  if (owner_array == NULL || input_array == NULL) {
    status = -1;
  } else {
    result = (jbyteArray)(*env)->CallObjectMethod(env, target, method, owner_array, input_array);
    if ((*env)->ExceptionCheck(env)) {
      (*env)->ExceptionClear(env);
      result = NULL;
      status = -1;
    } else if (result == NULL) {
      /* Kotlin refused the operation: tampered blob, foreign owner/key or keystore failure. */
      status = 1;
    } else {
      result_len = (*env)->GetArrayLength(env, result);
      if (result_len <= 0) {
        status = 1;
      } else {
        buffer = (uint8_t *)malloc((size_t)result_len);
        if (buffer == NULL) {
          status = -1;
        } else {
          (*env)->GetByteArrayRegion(env, result, 0, result_len, (jbyte *)buffer);
          if ((*env)->ExceptionCheck(env)) {
            (*env)->ExceptionClear(env);
            free(buffer);
            status = -1;
          } else {
            *out = buffer;
            *out_len = (size_t)result_len;
            status = 0;
          }
        }
      }
    }
  }
  if (result != NULL) {
    (*env)->DeleteLocalRef(env, result);
  }
  if (input_array != NULL) {
    (*env)->DeleteLocalRef(env, input_array);
  }
  if (owner_array != NULL) {
    (*env)->DeleteLocalRef(env, owner_array);
  }
  flora_detach_env(&thread);
  return status;
}

static int32_t flora_state_seal(const uint8_t *owner, size_t owner_len, const uint8_t *plain,
                                size_t plain_len, uint8_t **out, size_t *out_len) {
  return flora_state_call(g_state_seal, owner, owner_len, plain, plain_len, out, out_len);
}

static int32_t flora_state_unseal(const uint8_t *owner, size_t owner_len, const uint8_t *sealed,
                                  size_t sealed_len, uint8_t **out, size_t *out_len) {
  return flora_state_call(g_state_unseal, owner, owner_len, sealed, sealed_len, out, out_len);
}

static void flora_state_free(uint8_t *bytes, size_t len) {
  (void)len;
  free(bytes);
}

/* Registers the AndroidKeyStore-backed seal/unseal callbacks and the private state directory. */
static jint JNICALL flora_native_configure_state_store(JNIEnv *env, jobject self, jstring path) {
  const flora_ffi_symbols *symbols = flora_symbols(env);
  const char *utf8 = NULL;
  jsize length = 0;
  flora_ffi_state_host host;
  int32_t status = 0;

  if (symbols == NULL) {
    return -1;
  }
  if (symbols->set_state_host == NULL || symbols->set_state_dir == NULL) {
    return -1;
  }
  if (path == NULL || self == NULL) {
    return FLORA_FFI_INVALID_ARGUMENT;
  }
  if (g_state_seal == NULL || g_state_unseal == NULL) {
    return -1;
  }
  pthread_mutex_lock(&g_state_lock);
  if (g_state_instance == NULL) {
    g_state_instance = (*env)->NewGlobalRef(env, self);
  }
  pthread_mutex_unlock(&g_state_lock);
  if (g_state_instance == NULL) {
    return -1;
  }
  utf8 = (*env)->GetStringUTFChars(env, path, NULL);
  if (utf8 == NULL) {
    if ((*env)->ExceptionCheck(env)) {
      (*env)->ExceptionClear(env);
    }
    return -1;
  }
  length = (*env)->GetStringUTFLength(env, path);
  host.seal = flora_state_seal;
  host.unseal = flora_state_unseal;
  host.free_bytes = flora_state_free;
  status = symbols->set_state_host(&host);
  if (status == FLORA_FFI_OK) {
    status = symbols->set_state_dir((const uint8_t *)utf8, (size_t)length);
  }
  (*env)->ReleaseStringUTFChars(env, path, utf8);
  return (jint)status;
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
  static const JNINativeMethod methods[] = {
      {"flora_ffi_abi_version", "()I", (void *)flora_native_abi_version},
      {"flora_ffi_subscribe", "(I)J", (void *)flora_native_subscribe},
      {"flora_ffi_unsubscribe", "(J)I", (void *)flora_native_unsubscribe},
      {"flora_ffi_poll_events", "(I[J)[B", (void *)flora_native_poll_events},
      {"flora_ffi_command", "(IJ[B)I", (void *)flora_native_command},
      {"flora_ffi_cancel", "(J)I", (void *)flora_native_cancel},
      {"configureStateStore", "(Ljava/lang/String;)I",
       (void *)flora_native_configure_state_store},
  };
  JNIEnv *env = NULL;
  jclass native_class = NULL;

  (void)reserved;
  g_vm = vm;
  if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) {
    return JNI_ERR;
  }
  native_class = (*env)->FindClass(env, FLORA_FFI_NATIVE_CLASS);
  if (native_class == NULL) {
    (*env)->ExceptionClear(env);
    /* Loading still succeeds: the Kotlin side reports the ABI as unavailable instead. */
    return JNI_VERSION_1_6;
  }
  if ((*env)->RegisterNatives(env, native_class, methods,
                              (jint)(sizeof(methods) / sizeof(methods[0]))) != JNI_OK) {
    (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, native_class);
    return JNI_VERSION_1_6;
  }
  g_on_wake = (*env)->GetMethodID(env, native_class, "onFfiWake", "()V");
  if (g_on_wake == NULL) {
    (*env)->ExceptionClear(env);
  }
  g_state_seal = (*env)->GetMethodID(env, native_class, "onStateSeal", "([B[B)[B");
  if (g_state_seal == NULL) {
    (*env)->ExceptionClear(env);
  }
  g_state_unseal = (*env)->GetMethodID(env, native_class, "onStateUnseal", "([B[B)[B");
  if (g_state_unseal == NULL) {
    (*env)->ExceptionClear(env);
  }
  (*env)->DeleteLocalRef(env, native_class);
  return JNI_VERSION_1_6;
}
