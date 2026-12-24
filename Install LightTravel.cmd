@echo off
rem LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
rem Installs the LightTravel in this folder, or updates the one you have. Your settings stay.
rem Everything goes into one folder: %LOCALAPPDATA%\Programs\LightTravel
title LightTravel
if not exist "%~dp0lighttravel.exe" (
    echo Unpack the whole download first: right-click it and choose "Extract All".
    pause
    exit /b 1
)
"%~dp0lighttravel.exe" update --install
if errorlevel 1 (
    pause
    exit /b 1
)
