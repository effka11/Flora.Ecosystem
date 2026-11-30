//
//  FloraClientFfiBridge.h — bridging header of the flora-client-ffi Expo module.
//
//  The Swift glue calls the C ABI directly. `apps/mobile/scripts/build_flora_client_ffi_ios.sh`
//  copies `flora_client_ffi.h` next to the vendored xcframework (`ios/include/`), and the podspec
//  puts `ios` on the header search path so this include resolves.
//
#include "include/flora_client_ffi.h"
