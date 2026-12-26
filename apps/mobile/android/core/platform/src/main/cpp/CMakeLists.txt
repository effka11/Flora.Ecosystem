cmake_minimum_required(VERSION 3.22.1)
project(flora_fscp_jni C)

# Direct JNI shim for the packaged FSCP secure-push preview library
# (`libfscp_mobile_ffi.so`, wave 19b). The Rust library exports a plain C ABI
# (`fscp_mobile_generate_preview_keypair` / `fscp_mobile_open_notification_preview`)
# and legacy Expo-named JNI entry points; this shim binds our Kotlin object
# `social.flora.platform.FscpPreviewNative` with RegisterNatives and resolves
# the C ABI with dlopen/dlsym, so the platform code needs no Expo classes and
# no reflection.
add_library(flora_fscp_jni SHARED fscp_preview_jni.c)

if(ANDROID)
  target_link_options(flora_fscp_jni PRIVATE "-Wl,-z,max-page-size=16384")
endif()

set_target_properties(flora_fscp_jni PROPERTIES
  C_STANDARD 11
  C_STANDARD_REQUIRED ON)
