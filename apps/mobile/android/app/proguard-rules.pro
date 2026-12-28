# Add project specific ProGuard rules here.
# By default, the flags in this file are appended to flags specified
# in /usr/local/Cellar/android-sdk/24.3.3/tools/proguard/proguard-android.txt
# You can edit the include path and order by changing the proguardFiles
# directive in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# Add any project specific keep options here:

# JNI shims resolve these classes and methods by name (RegisterNatives / FindClass).
-keep class social.flora.ffi.FloraClientFfiNative { *; }
-keep class social.flora.platform.FscpPreviewNative { *; }
-keep class social.flora.platform.media.FrcI { *; }
-keep class expo.modules.florafrci.FloraFrcINative { *; }

# Dagger annotations referenced by firebase/datatransport are compile-time only.
-dontwarn javax.inject.**
