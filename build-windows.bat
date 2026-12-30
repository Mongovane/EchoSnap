@echo off
chcp 65001 >nul
echo [EchoSnap] Checking Rust toolchain...
where cargo >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust cargo not found. Install from https://rustup.rs and restart terminal.
    pause
    exit /b 1
)

echo [EchoSnap] Building standalone Windows executable (x86_64-pc-windows-msvc)...
cargo build --release -p echosnap-app --features tauri/custom-protocol --target x86_64-pc-windows-msvc
if errorlevel 1 (
    echo ERROR: Build failed. Ensure Visual Studio Build Tools (C++ desktop workload) is installed.
    pause
    exit /b 1
)

if not exist dist mkdir dist
copy /Y target\x86_64-pc-windows-msvc\release\EchoSnap.exe dist\EchoSnap.exe >nul
echo.
echo SUCCESS: Standalone executable is ready at dist\EchoSnap.exe
echo Double-click dist\EchoSnap.exe to run directly on Windows 10/11.
pause
