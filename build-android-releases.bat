@echo off
setlocal
rem Let Windows PowerShell load its own signing modules when called from PowerShell 7.
set "PSModulePath="
set "result=1"
pushd "%~dp0" || goto finish

echo [1/2] Building Android ARM64 release...
call :build
if errorlevel 1 goto done

echo [2/2] Building Android ARM64 E-Ink release...
call :build -EInk
if errorlevel 1 goto done

set "result=0"
echo Both signed APKs are ready in "%CD%\dist"
:done
popd
:finish
if not "%result%"=="0" echo Build failed. See the error above.
if /i not "%~1"=="--no-pause" pause
exit /b %result%

:build
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "scripts\build-android.ps1" -Profile release -Abi arm64-v8a %*
exit /b %errorlevel%
