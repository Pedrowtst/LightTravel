@echo off
rem Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
rem Installs the Lightsuit in this folder, or updates the one you have. Your settings stay.
rem Everything goes into one folder: %LOCALAPPDATA%\Programs\Lightsuit
title Lightsuit
if not exist "%~dp0lightsuit.exe" (
    echo Unpack the whole download first: right-click it and choose "Extract All".
    pause
    exit /b 1
)
"%~dp0lightsuit.exe" update --install
if errorlevel 1 (
    pause
    exit /b 1
)
