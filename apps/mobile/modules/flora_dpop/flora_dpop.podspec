Pod::Spec.new do |s|
  s.name           = 'flora-dpop'
  s.version        = '1.0.0'
  s.summary        = 'Flora DPoP device key'
  s.description    = 'Non-exportable P-256 Secure Enclave key and RFC 9449 proof primitives for Flora mobile.'
  s.author         = 'Flora Ecosystem'
  s.homepage       = 'https://flora.social'
  s.platforms      = { :ios => '15.1' }
  s.source         = { :git => '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.source_files = 'ios/**/*.swift'
end
