@echo off
setlocal
cd /d "%~dp0Run" || exit /b 1
set "HNTR_PROFILE="
start "" "vodka-launcher.exe"
