@echo off
setlocal
cd /d "%~dp0"
if exist "%~dp0build\cargo\bin\cargo.exe" (
    set "CARGO_HOME=%~dp0build\cargo"
    set "RUSTUP_HOME=%~dp0build\rustup"
    set "PATH=%~dp0build\cargo\bin;%PATH%"
)
cargo.exe %*
exit /b %ERRORLEVEL%
