@echo off
REM Script de packaging pour xfinder - Version portable

echo ========================================
echo   xfinder - Packaging Release
echo ========================================
echo.

REM Créer le dossier de distribution
set DIST_DIR=xfinder-portable
if exist %DIST_DIR% rmdir /s /q %DIST_DIR%
mkdir %DIST_DIR%

echo [1/4] Copie de l'executable...
copy target\release\xfinder.exe %DIST_DIR%\

echo [2/4] Copie de la DLL ONNX Runtime...
copy target\release\onnxruntime.dll %DIST_DIR%\

echo [3/4] Copie des modeles IA...
xcopy /E /I /Y models %DIST_DIR%\models

echo [4/4] Copie des fichiers additionnels...
copy README.md %DIST_DIR%\ 2>nul
copy LICENSE %DIST_DIR%\ 2>nul

echo.
echo ========================================
echo   Package cree: %DIST_DIR%
echo ========================================
echo.
echo Pour distribuer: Compressez le dossier %DIST_DIR%
echo L'utilisateur doit juste extraire et lancer xfinder.exe
echo.
pause
