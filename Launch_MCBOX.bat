@echo off
setlocal
cd /d "%~dp0"

if exist "%~dp0target\fast\studio-engine.exe" goto run_fast
if exist "%~dp0target\release\studio-engine.exe" goto run_release

echo Building MCBOX (Horizon-Native Rust Studio)...
cargo build --profile fast --ignore-rust-version -p studio-engine --bin studio-engine
if errorlevel 1 (
    echo.
    echo Build failed. Press any key to close...
    pause >nul
    exit /b 1
)

:run_fast
start "MCBOX" /D "%~dp0" "%~dp0target\fast\studio-engine.exe" %*
exit /b 0

:run_release
start "MCBOX" /D "%~dp0" "%~dp0target\release\studio-engine.exe" %*
exit /b 0
