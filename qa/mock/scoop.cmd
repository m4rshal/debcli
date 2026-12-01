@echo off
rem Mock scoop for QA of apt. "update *" only writes a marker line to DEBCLI_MOCK_LOG.
rem MOCK_SCOOP_MODE: outdated (default) | clean | fail
rem MOCK_SCOOP_UPGRADE_EXIT: exit code returned by "update *" (default 0)
if not "%DEBCLI_MOCK_LOG%"=="" echo scoop %*>>"%DEBCLI_MOCK_LOG%"
if "%MOCK_SCOOP_UPGRADE_EXIT%"=="" set MOCK_SCOOP_UPGRADE_EXIT=0
if "%MOCK_SCOOP_MODE%"=="" set MOCK_SCOOP_MODE=outdated
if "%1"=="status" goto status
if "%1"=="list" goto list
if "%1"=="update" goto update
echo mock scoop: unsupported command %* 1>&2
exit /b 9

:status
if "%MOCK_SCOOP_MODE%"=="fail" (
  echo mock scoop: cannot read buckets 1>&2
  exit /b 2
)
if "%MOCK_SCOOP_MODE%"=="clean" (
  echo Scoop is up to date.
  echo Everything is ok!
  exit /b 0
)
type "%~dp0data\scoop-status.txt"
exit /b 0

:list
type "%~dp0data\scoop-list.txt"
exit /b 0

:update
if not "%DEBCLI_MOCK_LOG%"=="" echo UPGRADE_ALL scoop>>"%DEBCLI_MOCK_LOG%"
echo mock scoop: update * (simulated, nothing changed)
exit /b %MOCK_SCOOP_UPGRADE_EXIT%
