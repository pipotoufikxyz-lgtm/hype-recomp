@echo off
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0add_language.ps1" %1
pause
