@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
cd /d "D:\KF\BrickDeck\src-tauri"
cargo build --release 2>&1 | findstr /i "error warning Finished"
if errorlevel 1 (
  echo Build succeeded with no errors or warnings
)

