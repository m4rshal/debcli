@echo off
rem Mock winget for QA of apt. It never upgrades anything: "upgrade --all" only writes a marker
rem line to DEBCLI_MOCK_LOG so QA can prove the real action was not taken.
rem MOCK_WINGET_MODE: updates (default) | none | fail
rem MOCK_WINGET_UPGRADE_EXIT: exit code returned by "upgrade --all" (default 0)
if not "%DEBCLI_MOCK_LOG%"=="" echo winget %*>>"%DEBCLI_MOCK_LOG%"
if "%MOCK_WINGET_UPGRADE_EXIT%"=="" set MOCK_WINGET_UPGRADE_EXIT=0
if "%MOCK_WINGET_MODE%"=="" set MOCK_WINGET_MODE=updates
if "%1"=="list" goto list
if "%1"=="upgrade" goto upgrade
echo mock winget: unsupported command %* 1>&2
exit /b 9

:list
type "%~dp0data\winget-list.txt"
exit /b 0

:upgrade
echo %* | findstr /C:"--all" >nul
if not errorlevel 1 goto upgrade_all
if "%MOCK_WINGET_MODE%"=="fail" (
  echo mock winget: source unavailable 1>&2
  exit /b 5
)
if "%MOCK_WINGET_MODE%"=="none" (
  echo No installed package found matching input criteria.
  exit /b 0
)
type "%~dp0data\winget-upgrade.txt"
exit /b 0

:upgrade_all
if not "%DEBCLI_MOCK_LOG%"=="" echo UPGRADE_ALL winget>>"%DEBCLI_MOCK_LOG%"
echo mock winget: upgrade --all (simulated, nothing changed)
exit /b %MOCK_WINGET_UPGRADE_EXIT%
