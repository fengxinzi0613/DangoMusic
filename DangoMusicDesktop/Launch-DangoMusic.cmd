@echo off
setlocal
cd /d "%~dp0"
set "dango_java=javaw.exe"
if defined JAVA_HOME if exist "%JAVA_HOME%\bin\javaw.exe" set "dango_java=%JAVA_HOME%\bin\javaw.exe"
if "%dango_java%"=="javaw.exe" if exist "%~dp0..\env\jdk21\jdk-21.0.13.1+2\bin\javaw.exe" set "dango_java=%~dp0..\env\jdk21\jdk-21.0.13.1+2\bin\javaw.exe"
if "%dango_java%"=="javaw.exe" (
    where javaw.exe >nul 2>&1
    if errorlevel 1 (
        echo Java 21 is required. Set JAVA_HOME to your JDK 21 installation.
        pause
        exit /b 1
    )
)

set "dango_tmp=%TEMP%"
if exist "%~dp0..\env\tmp\." set "dango_tmp=%~dp0..\env\tmp"
set "dango_lib=%~dp0build\install\dangomusic-desktop\lib"
if not exist "%dango_lib%\dangomusic-desktop.jar" (
    echo Build the desktop app with gradlew.bat installDist first.
    pause
    exit /b 1
)

start "" "%dango_java%" "-Djava.io.tmpdir=%dango_tmp%" -cp "%dango_lib%\*" me.sorihiko.dango.desktop.MainKt %*
