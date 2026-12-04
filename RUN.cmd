@echo off
setlocal
chcp 65001 >nul
if not exist "%WINDIR%\System32\vcruntime140.dll" (
  echo Microsoft Visual C++ Redistributable x64 is required to run VIctory-Vega-Lab.
  echo Install it from the official Microsoft download:
  echo https://aka.ms/vc14/vc_redist.x64.exe
  echo.
  pause
  exit /b 50
)
pushd "%~dp0" || exit /b 1
powershell.exe -NoLogo -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0scripts\launcher.ps1"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" (
  echo.
  echo Launcher exited with code %RC%.
  pause
)
exit /b %RC%
