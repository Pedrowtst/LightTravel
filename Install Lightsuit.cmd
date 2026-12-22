@echo off
rem Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
rem Installs the Lightsuit in this folder, or updates the one you have. Your settings stay.
rem Everything goes into one folder: %LOCALAPPDATA%\Programs\Lightsuit
title Lightsuit
if not exist "%~dp0uv.exe" (
    echo Unpack the whole download first: right-click it and choose "Extract All".
    pause
    exit /b 1
)
if not defined LIGHTSUIT_FOLDER set "LIGHTSUIT_FOLDER=%LOCALAPPDATA%\Programs\Lightsuit"
if not defined UV_PYTHON_INSTALL_DIR set "UV_PYTHON_INSTALL_DIR=%LIGHTSUIT_FOLDER%\python"
if not defined UV_CACHE_DIR set "UV_CACHE_DIR=%LIGHTSUIT_FOLDER%\cache"
set UV_PYTHON_PREFERENCE=only-managed
set UV_PYTHON_INSTALL_BIN=0
set UV_PYTHON_INSTALL_REGISTRY=0
set UV_NO_CONFIG=1
"%~dp0uv.exe" run --no-project --python 3.14 -- python -I "%~dp0src\lightsuit\update.py" --install
if errorlevel 1 (
    pause
    exit /b 1
)
