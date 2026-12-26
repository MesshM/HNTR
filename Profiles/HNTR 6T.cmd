@echo off
setlocal
cd /d "%~dp0..\Run" || exit /b 1
set "HNTR_PROFILE=6T"
start "" "vodka-launcher.exe"
