@echo off
rem YTDL for Windows: prepares a private Python on the first start, then opens
rem the control panel (tui.py). Nothing is installed outside this folder.
chcp 65001 >nul
setlocal
cd /d "%~dp0"
title YTDL

set "PYDIR=%~dp0python_embedded"
set "PYEXE=%PYDIR%\python.exe"
set "PYURL=https://www.python.org/ftp/python/3.13.5/python-3.13.5-embed-amd64.zip"

if not exist "%PYEXE%" (
    call :install_python || goto :failed
)
fc /b "%~dp0requirements.txt" "%PYDIR%\requirements.installed" >nul 2>&1 || (
    call :install_packages || goto :failed
)

"%PYEXE%" "%~dp0tui.py" %*
exit /b %errorlevel%


:install_python
echo.
echo   Preparing YTDL. The first start downloads Python and takes a few minutes.
echo.
echo   [1/3] Downloading Python...
curl.exe -fL --retry 3 -s -o "%TEMP%\ytdl-python.zip" "%PYURL%" || exit /b 1
mkdir "%PYDIR%" 2>nul
tar -xf "%TEMP%\ytdl-python.zip" -C "%PYDIR%" || exit /b 1
del /f /q "%TEMP%\ytdl-python.zip"
if not exist "%PYEXE%" exit /b 1
rem Let the embedded Python see pip and site-packages
(
    echo python313.zip
    echo .
    echo Scripts
    echo Lib\site-packages
    echo import site
) > "%PYDIR%\python313._pth"
echo   [2/3] Installing pip...
curl.exe -fL --retry 3 -s -o "%TEMP%\ytdl-get-pip.py" "https://bootstrap.pypa.io/get-pip.py" || exit /b 1
"%PYEXE%" "%TEMP%\ytdl-get-pip.py" --no-warn-script-location --disable-pip-version-check -q || exit /b 1
del /f /q "%TEMP%\ytdl-get-pip.py"
exit /b 0


:install_packages
echo   [3/3] Installing packages...
"%PYEXE%" -m pip install -r "%~dp0requirements.txt" --no-warn-script-location --disable-pip-version-check -q || exit /b 1
copy /y "%~dp0requirements.txt" "%PYDIR%\requirements.installed" >nul
rem Deno lets yt-dlp read YouTube's player code (more formats, fewer 403 errors)
echo   Installing Deno for YouTube...
"%PYEXE%" -m pip install deno --no-warn-script-location --disable-pip-version-check -q
rem FFmpeg gives HD quality and MP3; the control panel can also install it later
"%PYEXE%" "%~dp0tui.py" --install-ffmpeg
exit /b 0


:failed
echo.
echo   Setup did not finish. Check your internet connection and run launcher.bat again.
echo   If it keeps failing, delete the python_embedded folder and try once more.
pause
exit /b 1
