@echo off
cd /d C:\Users\Egor\Desktop\Flora.Ecosystem
set EXPO_PUBLIC_API_URL=http://127.0.0.1:5290
set REACT_NATIVE_PACKAGER_HOSTNAME=127.0.0.1
set EXPO_DEV_SERVER_LISTEN_ADDRESS=127.0.0.1
set EXPO_OFFLINE=1
call "C:\Program Files (x86)\Nodist\bin\npm.cmd" run dev:usb --workspace=@flora/mobile
