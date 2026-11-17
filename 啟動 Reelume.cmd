@echo off
cd /d "%~dp0"
if exist "release\windows\reelume-native.exe" (
  start "" "release\windows\reelume-native.exe"
  exit /b
)
echo Rust Windows package is not available. This release is validated on macOS Intel.
pause
exit /b 1
