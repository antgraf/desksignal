@echo off
setlocal
call "%~dp0build.bat" || exit /b 1
start "" /d "%~dp0target\x86_64-pc-windows-msvc\release" "%~dp0target\x86_64-pc-windows-msvc\release\desksignal.exe"
exit /b %errorlevel%
