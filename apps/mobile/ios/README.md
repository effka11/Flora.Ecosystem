# iOS project

The Xcode project is generated on macOS and committed to this directory.
Expo prebuild cannot run on Windows (`Run prebuild from macOS or Linux`), so
the first generation and every Pod install are user-run steps:

```sh
cd apps/mobile
npx expo prebuild --platform ios --no-install
cd ios && pod install
```

Rules:

- `Pods/`, `build/`, `DerivedData/` and `xcuserdata/` are not committed.
- `Podfile.lock` and the generated `.xcodeproj`/`.xcworkspace` are committed once
  the project is generated on macOS.
- Native SwiftUI shell sources live inside the committed project; the Android
  counterpart lives in `../android`.
