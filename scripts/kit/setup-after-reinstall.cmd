@echo off
rem Cosmos 7.1 - double-click to run setup-after-reinstall.ps1 from this folder.
rem "-ExecutionPolicy Bypass" applies to this one PowerShell process only; it does not
rem change the system's execution policy.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup-after-reinstall.ps1" -Kit "%~dp0."
echo.
pause
