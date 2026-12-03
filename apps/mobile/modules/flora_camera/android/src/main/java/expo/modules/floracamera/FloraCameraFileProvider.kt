package expo.modules.floracamera

import androidx.core.content.FileProvider

/**
 * Dedicated FileProvider subclass: manifest merger matches providers by class
 * name, so a unique class keeps this authority separate from the APK updater
 * and other FileProvider users in the merged manifest.
 */
class FloraCameraFileProvider : FileProvider()
