@echo off
setlocal
rem Parse the whole sequence before Git can replace this script.
(
    if exist "%~dp0.git" (
        git -C "%~dp0." switch main && (
            git -C "%~dp0." pull --ff-only --no-rebase --no-autostash origin main && call "%~dp0build.bat"
        )
    ) else (
        call "%~dp0build.bat"
    )
    call exit /b %%errorlevel%%
)
