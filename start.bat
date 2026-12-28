@echo off
setlocal
call "%~dp0build.bat" || exit /b 1
start "" /d "%~dp0target\release" "%~dp0target\release\desksignal.exe"
exit /b %errorlevel%
