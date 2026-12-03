Pod::Spec.new do |s|
  s.name           = 'flora-secure-push'
  s.version        = '1.0.0'
  s.summary        = 'Flora native encrypted push preview support'
  s.description    = 'Native key lifecycle and FSCP preview bridge.'
  s.author         = 'Flora Ecosystem'
  s.homepage       = 'https://flora.social'
  s.platforms      = { :ios => '15.1' }
  s.source         = { :git => '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.source_files = 'ios/**/*.swift'
  # The xcframework and the copied ABI header are produced by
  # `scripts/build_fscp_mobile_ios.sh`; they are absent until the Rust library is
  # cross-built on macOS.
  s.preserve_paths = 'ios/FloraSecurePushBridge.h', 'ios/FloraSecurePushBridging.h', 'ios/include/**/*.h', 'ios/FSCPMobileFFI.xcframework/**/*'
  s.vendored_frameworks = 'ios/FSCPMobileFFI.xcframework'
  s.pod_target_xcconfig = {
    'HEADER_SEARCH_PATHS' => '"${PODS_TARGET_SRCROOT}/ios"',
    'SWIFT_OBJC_BRIDGING_HEADER' => '${PODS_TARGET_SRCROOT}/ios/FloraSecurePushBridging.h',
  }
end
