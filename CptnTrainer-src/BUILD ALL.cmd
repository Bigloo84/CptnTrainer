rem CptnTrainer - a standalone in-game trainer
rem Copyright (C) 2025-2026 CptnMath
rem
rem License: GNU Affero General Public License v3 with additional terms
rem (attribution is mandatory in any reuse, including AI-generated output).
rem See the LICENSE file at the repository root. This notice must not be
rem removed.

@echo off
rem Build the trainer DLL and the injector, then drop both binaries in
rem the release folder. Each binary is copied only after its own build
rem succeeds. Every .rs timestamp is bumped first (via PowerShell) so
rem cargo really recompiles the local crates; third-party deps stay cached.
rem Paths are relative to this script's own folder.
setlocal
set "ROOT=%~dp0"
set "OUT=%ROOT%.."

echo === CptnTrainer.dll ===
powershell -NoProfile -Command "Get-ChildItem -Recurse -Filter *.rs '%ROOT%Trainer src' | ForEach-Object { $_.LastWriteTime = Get-Date }"
pushd "%ROOT%Trainer src"
call cargo build --release
if errorlevel 1 goto :fail
popd

del /q "%OUT%\CptnTrainer.dll" 2>nul
copy /y "%ROOT%Trainer src\target\release\CptnTrainer.dll" "%OUT%\CptnTrainer.dll" >nul
if errorlevel 1 goto :fail

echo === CptnTrainer-Injector.exe ===
powershell -NoProfile -Command "Get-ChildItem -Recurse -Filter *.rs '%ROOT%DLL Injector' | ForEach-Object { $_.LastWriteTime = Get-Date }"
pushd "%ROOT%DLL Injector"
call cargo build --release
if errorlevel 1 goto :fail
popd

del /q "%OUT%\CptnTrainer-Injector.exe" 2>nul
copy /y "%ROOT%DLL Injector\target\release\CptnTrainer-Injector.exe" "%OUT%\CptnTrainer-Injector.exe" >nul
if errorlevel 1 goto :fail
copy /y "%ROOT%DLL Injector\target\release\CptnTrainer_Injector.pdb" "%OUT%\CptnTrainer_Injector.pdb" >nul 2>nul

echo.
echo Done: CptnTrainer.dll -^> %OUT%
echo Done: CptnTrainer-Injector.exe -^> %OUT%
pause
exit /b 0

:fail
echo.
echo BUILD FAILED
pause
exit /b 1
