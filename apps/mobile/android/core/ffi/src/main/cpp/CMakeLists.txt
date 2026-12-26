cmake_minimum_required(VERSION 3.22.1)
project(flora_ffi_jni C)

# The ABI header stays single-source in the Rust crate (`products/flora_client/crates/
# flora_client_ffi/include/flora_client_ffi.h`); the JNI shim only forwards to it.
# apps/mobile/android/core/ffi/src/main/cpp -> repository root (8 levels up).
set(FLORA_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../../../..")
get_filename_component(FLORA_REPO_ROOT "${FLORA_REPO_ROOT}" ABSOLUTE)
set(FLORA_FFI_INCLUDE_DIR "${FLORA_REPO_ROOT}/products/flora_client/crates/flora_client_ffi/include")

if(NOT EXISTS "${FLORA_FFI_INCLUDE_DIR}/flora_client_ffi.h")
  message(FATAL_ERROR
    "flora_client_ffi.h not found under ${FLORA_FFI_INCLUDE_DIR}. "
    "Build the Android library from a full repository checkout.")
endif()

# JNI shim output name distinct from the module wrapper's libflora_client_ffi_jni.so.
add_library(flora_ffi_jni SHARED flora_client_ffi_jni.c)
target_include_directories(flora_ffi_jni PRIVATE "${FLORA_FFI_INCLUDE_DIR}")

# Android 15+ devices may use 16 KiB memory pages; NDK r27 still links 4 KiB by
# default. Align the JNI shim like the Rust FFI libraries (see .cargo/config.toml).
if(ANDROID)
  target_link_options(flora_ffi_jni PRIVATE "-Wl,-z,max-page-size=16384")
endif()

set_target_properties(flora_ffi_jni PROPERTIES
  C_STANDARD 11
  C_STANDARD_REQUIRED ON)
