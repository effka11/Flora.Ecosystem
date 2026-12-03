Pod::Spec.new do |s|
  s.name           = 'flora-files'
  s.version        = '1.0.0'
  s.summary        = 'Flora native document picker and cache importer'
  s.description    = 'Document picking, cache import and cache-only file inspection for the Flora mobile shell.'
  s.author         = 'Flora Ecosystem'
  s.homepage       = 'https://flora.social'
  s.platforms      = { :ios => '15.1' }
  s.source         = { :git => '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.source_files = 'ios/**/*.swift'
end
