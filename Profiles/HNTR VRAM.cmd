@echo off
setlocal
cd /d "%~dp0..\Run" || exit /b 1
set "HNTR_PROFILE=VRAM"
start "" "vodka-launcher.exe"
