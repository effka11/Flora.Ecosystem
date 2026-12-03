Pod::Spec.new do |s|
  s.name           = 'flora-camera'
  s.version        = '1.0.0'
  s.summary        = 'Flora native camera and photo library picker'
  s.description    = 'Expo module over PHPickerViewController and UIImagePickerController with a typed asset payload.'
  s.author         = 'Flora Ecosystem'
  s.homepage       = 'https://flora.social'
  s.platforms      = { :ios => '15.1' }
  s.source         = { :git => '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.source_files = 'ios/**/*.swift'
  s.frameworks = 'AVFoundation', 'ImageIO', 'PhotosUI', 'UIKit'
end
