@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "PSModulePath=%SystemRoot%\System32\WindowsPowerShell\v1.0\Modules"
pushd "%~dp0" || exit /b 1
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0tools\Release.ps1" %*
set "result=%ERRORLEVEL%"
popd
if not "%result%"=="0" echo Release tool stopped with code %result%.
if "%~1"=="" pause
exit /b %result%
