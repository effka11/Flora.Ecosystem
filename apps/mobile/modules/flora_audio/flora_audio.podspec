Pod::Spec.new do |s|
  s.name           = 'flora-audio'
  s.version        = '1.0.0'
  s.summary        = 'Flora native voice recording support'
  s.description    = 'AVAudioRecorder based voice recording for Flora mobile.'
  s.author         = 'Flora Ecosystem'
  s.homepage       = 'https://flora.social'
  s.platforms      = { :ios => '15.1' }
  s.source         = { :git => '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.source_files = 'ios/**/*.swift'
end
