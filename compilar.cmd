@echo off
setlocal
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if exist "target\llvm-mingw-20261215-ucrt-x86_64\bin\dlltool.exe" (
  set "PATH=%CD%\target\llvm-mingw-20261215-ucrt-x86_64\bin;%PATH%"
  for /f "delims=" %%R in ('rustc --print sysroot') do set "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=%%R\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained\x86_64-w64-mingw32-gcc.exe"
)
cargo build --release --locked
if errorlevel 1 (
  echo Check your Rust and Windows linker installation.
  pause
  exit /b 1
)
if /i "%~1"=="--build-only" exit /b 0
start "" "%~dp0target\release\printerino.exe"
