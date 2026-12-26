/*
 * fscp_preview_jni.c — JNI shim of the secure-push preview C ABI (core/platform).
 *
 * `libfscp_mobile_ffi.so` exports a plain C ABI:
 *   fscp_mobile_generate_preview_keypair(char *output, size_t output_len) -> int32_t
 *   fscp_mobile_open_notification_preview(wire, recipient, installation, key_id,
 *       private_key, char *output, size_t output_len) -> int32_t
 *
 * The shim binds `social.flora.platform.FscpPreviewNative` with RegisterNatives
 * and forwards to the C ABI resolved via dlopen/dlsym. Outputs are returned as
 * UTF-8 byte arrays so Kotlin decodes real UTF-8 (emoji/BMP) without modified
 * UTF-8 pitfalls. Failures return null; callers fall back to generic text.
 */
#include <jni.h>
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define FSCP_JNI_CLASS "social/flora/platform/FscpPreviewNative"
#define FSCP_LIBRARY "libfscp_mobile_ffi.so"

#define FSCP_PREVIEW_OK 0
#define FSCP_PREVIEW_OUTPUT_TOO_SMALL -3

typedef int32_t (*fscp_generate_fn)(char *output, size_t output_len);
typedef int32_t (*fscp_open_fn)(const char *wire,
                                const char *recipient_user_uuid,
                                const char *installation_uuid,
                                const char *preview_key_id,
                                const char *private_key_base64_url,
                                char *output,
                                size_t output_len);

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static int g_loaded = 0;
static fscp_generate_fn g_generate = NULL;
static fscp_open_fn g_open = NULL;

static int fscp_ensure_loaded(void) {
  pthread_mutex_lock(&g_lock);
  if (!g_loaded) {
    void *library = dlopen(FSCP_LIBRARY, RTLD_NOW | RTLD_LOCAL);
    if (library != NULL) {
      *(void **)(&g_generate) = dlsym(library, "fscp_mobile_generate_preview_keypair");
      *(void **)(&g_open) = dlsym(library, "fscp_mobile_open_notification_preview");
      if (g_generate != NULL && g_open != NULL) {
        g_loaded = 1;
      }
    }
  }
  int ready = g_loaded;
  pthread_mutex_unlock(&g_lock);
  return ready;
}

static jbyteArray fscp_to_bytes(JNIEnv *env, const char *value) {
  if (value == NULL) {
    return NULL;
  }
  size_t length = strlen(value);
  jbyteArray out = (*env)->NewByteArray(env, (jsize)length);
  if (out == NULL) {
    return NULL;
  }
  (*env)->SetByteArrayRegion(env, out, 0, (jsize)length, (const jbyte *)value);
  return out;
}

static jbyteArray JNICALL fscp_native_generate_keypair(JNIEnv *env, jobject self) {
  (void)self;
  if (!fscp_ensure_loaded()) {
    return NULL;
  }
  size_t capacity = 1024;
  for (int attempt = 0; attempt < 2; attempt += 1) {
    char *buffer = (char *)malloc(capacity);
    if (buffer == NULL) {
      return NULL;
    }
    buffer[0] = '\0';
    int32_t status = g_generate(buffer, capacity);
    if (status == FSCP_PREVIEW_OK) {
      buffer[capacity - 1] = '\0';
      jbyteArray result = fscp_to_bytes(env, buffer);
      free(buffer);
      return result;
    }
    free(buffer);
    if (status != FSCP_PREVIEW_OUTPUT_TOO_SMALL) {
      return NULL;
    }
    capacity *= 4;
  }
  return NULL;
}

static jbyteArray JNICALL fscp_native_open_preview(JNIEnv *env,
                                                   jobject self,
                                                   jstring wire,
                                                   jstring recipient_user_uuid,
                                                   jstring installation_uuid,
                                                   jstring preview_key_id,
                                                   jstring private_key_base64_url) {
  (void)self;
  if (wire == NULL || recipient_user_uuid == NULL || installation_uuid == NULL ||
      preview_key_id == NULL || private_key_base64_url == NULL) {
    return NULL;
  }
  if (!fscp_ensure_loaded()) {
    return NULL;
  }
  const char *c_wire = (*env)->GetStringUTFChars(env, wire, NULL);
  const char *c_recipient = (*env)->GetStringUTFChars(env, recipient_user_uuid, NULL);
  const char *c_installation = (*env)->GetStringUTFChars(env, installation_uuid, NULL);
  const char *c_key_id = (*env)->GetStringUTFChars(env, preview_key_id, NULL);
  const char *c_private_key = (*env)->GetStringUTFChars(env, private_key_base64_url, NULL);
  jbyteArray result = NULL;

  if (c_wire != NULL && c_recipient != NULL && c_installation != NULL &&
      c_key_id != NULL && c_private_key != NULL) {
    size_t capacity = 4096;
    for (int attempt = 0; attempt < 3; attempt += 1) {
      char *buffer = (char *)malloc(capacity);
      if (buffer == NULL) {
        break;
      }
      buffer[0] = '\0';
      int32_t status = g_open(c_wire, c_recipient, c_installation, c_key_id, c_private_key,
                              buffer, capacity);
      if (status == FSCP_PREVIEW_OK) {
        buffer[capacity - 1] = '\0';
        result = fscp_to_bytes(env, buffer);
        free(buffer);
        break;
      }
      free(buffer);
      if (status != FSCP_PREVIEW_OUTPUT_TOO_SMALL) {
        break;
      }
      capacity *= 4;
    }
  }

  if (c_private_key != NULL) {
    (*env)->ReleaseStringUTFChars(env, private_key_base64_url, c_private_key);
  }
  if (c_key_id != NULL) {
    (*env)->ReleaseStringUTFChars(env, preview_key_id, c_key_id);
  }
  if (c_installation != NULL) {
    (*env)->ReleaseStringUTFChars(env, installation_uuid, c_installation);
  }
  if (c_recipient != NULL) {
    (*env)->ReleaseStringUTFChars(env, recipient_user_uuid, c_recipient);
  }
  if (c_wire != NULL) {
    (*env)->ReleaseStringUTFChars(env, wire, c_wire);
  }
  return result;
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
  static const JNINativeMethod methods[] = {
      {"nativeGenerateKeypair", "()[B", (void *)fscp_native_generate_keypair},
      {"nativeOpenPreview",
       "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;"
       "Ljava/lang/String;)[B",
       (void *)fscp_native_open_preview},
  };
  JNIEnv *env = NULL;
  (void)reserved;
  if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) {
    return JNI_ERR;
  }
  jclass clazz = (*env)->FindClass(env, FSCP_JNI_CLASS);
  if (clazz == NULL) {
    (*env)->ExceptionClear(env);
    return JNI_VERSION_1_6;
  }
  if ((*env)->RegisterNatives(env, clazz, methods,
                              (jint)(sizeof(methods) / sizeof(methods[0]))) != JNI_OK) {
    (*env)->ExceptionClear(env);
  }
  (*env)->DeleteLocalRef(env, clazz);
  return JNI_VERSION_1_6;
}
