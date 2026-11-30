Pod::Spec.new do |s|
  s.name           = 'flora-client-ffi'
  s.version        = '1.0.0'
  s.summary        = 'Flora.Client native core FFI bridge for Mobile'
  s.description    = 'Expo module over the flora-client-ffi C ABI: event pump, command surface and the host transport seam.'
  s.author         = 'Flora Ecosystem'
  s.homepage       = 'https://flora.social'
  s.platforms      = { :ios => '15.1' }
  s.source         = { :git => '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.source_files = 'ios/**/*.swift'
  # Produced by apps/mobile/scripts/build_flora_client_ffi_ios.sh; absent until the Rust library
  # is cross-built on macOS.
  s.preserve_paths = 'ios/FloraClientFfiBridge.h', 'ios/include/**/*.h', 'ios/FloraClientFfi.xcframework/**/*'
  s.vendored_frameworks = 'ios/FloraClientFfi.xcframework'
  s.pod_target_xcconfig = {
    'HEADER_SEARCH_PATHS' => '"${PODS_TARGET_SRCROOT}/ios"',
    'SWIFT_OBJC_BRIDGING_HEADER' => '${PODS_TARGET_SRCROOT}/ios/FloraClientFfiBridge.h',
  }
end
