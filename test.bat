@echo off
setlocal
call "%~dp0build.bat" || exit /b 1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\windows.ps1" test
exit /b %errorlevel%
