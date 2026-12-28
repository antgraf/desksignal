param([Parameter(Mandatory)][ValidateSet('setup', 'build', 'test')][string]$Action)

$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path $PSScriptRoot)
# See packages installed by setup even from a terminal with a stale PATH.
$env:Path += ';' + [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
$env:CARGO_BUILD_TARGET = 'x86_64-pc-windows-msvc'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$env:Path = "$cargoHome\bin;$env:Path"

# Other SDKs (including x86 installs) can appear earlier on PATH.
if (Test-Path "$env:ProgramFiles\dotnet\sdk\10.*") {
    $env:Path = "$env:ProgramFiles\dotnet;$env:Path"
}

function Invoke-Checked($program) {
    & $program @args
    if ($LASTEXITCODE -ne 0) { throw "$program $args failed ($LASTEXITCODE)." }
}

# A tray window hides on Close. Restrict shutdown to this checkout and session.
function Stop-LocalApp($outputDir) {
    $session = (Get-Process -Id $PID).SessionId
    foreach ($name in 'desksignal', 'desksignal-messages') {
        $exe = Join-Path $outputDir "$name.exe"
        foreach ($process in Get-Process -Name $name -ErrorAction SilentlyContinue) {
            if ($process.SessionId -ne $session -or $process.Path -ne $exe) { continue }
            # The helper normally exits when the app closes its stdin.
            if ($name -eq 'desksignal-messages' -and $process.WaitForExit(3000)) { continue }
            Write-Host "Stopping $exe (PID $($process.Id))"
            if (!$process.HasExited) { Stop-Process -InputObject $process -ErrorAction Stop }
            if (!$process.WaitForExit(5000)) { throw "Timed out stopping $exe." }
        }
    }
}

# Include paths as well as contents so renames, additions and removals invalidate a build.
function Get-ContentHash($path, $text) {
    $sha = [Security.Cryptography.SHA256]::Create()
    if ($path) { $bytes = [IO.File]::ReadAllBytes($path) } else { $bytes = [Text.Encoding]::UTF8.GetBytes($text) }
    try { [Convert]::ToBase64String($sha.ComputeHash([byte[]]$bytes)) }
    finally { $sha.Dispose() }
}

function Get-BuildFiles($directory) {
    foreach ($item in Get-ChildItem -LiteralPath $directory -Force) {
        if ($item.PSIsContainer) {
            if ($directory -eq 'ui' -and $item.Name -eq 'test') { continue }
            if ($item.Name -notin 'node_modules', 'bin', 'obj', 'dist') {
                Get-BuildFiles $item.FullName
            }
        } else {
            "$($item.FullName) $(Get-ContentHash $item.FullName)"
        }
    }
}

function Get-OutputState($patterns) {
    Get-Item -Path $patterns -ErrorAction SilentlyContinue | ForEach-Object {
        if ($_.PSIsContainer) { Get-ChildItem -LiteralPath $_.FullName -File -Recurse }
        else { $_ }
    } | Sort-Object FullName | ForEach-Object {
        "$($_.FullName) $($_.Length) $($_.LastWriteTimeUtc.Ticks)"
    }
}

function Invoke-IncrementalBuild($name, $inputs, $outputs, [scriptblock]$build) {
    $stamp = Join-Path $env:CARGO_TARGET_DIR "$name.inputs"
    $manifest = Get-ContentHash -text ((@($inputs) + (Get-ContentHash $PSCommandPath)) -join "`n")
    $current = Get-ContentHash -text ((Get-OutputState $outputs) -join "`n")
    if ((Test-Path $stamp) -and (Get-Content $stamp -Raw) -ceq "$manifest`n$current") {
        Write-Host "$name is up to date."
        return
    }
    if (Test-Path $stamp) { Remove-Item -LiteralPath $stamp }
    & $build
    $current = Get-ContentHash -text ((Get-OutputState $outputs) -join "`n")
    Set-Content -LiteralPath $stamp -Value "$manifest`n$current" -NoNewline -Encoding UTF8
}

function Find-Chrome {
    if ($env:CHROME_PATH) {
        if (!(Test-Path -LiteralPath $env:CHROME_PATH -PathType Leaf)) { throw 'Invalid CHROME_PATH.' }
        return $env:CHROME_PATH
    }
    foreach ($base in $env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:LOCALAPPDATA) {
        $exe = "$base\Google\Chrome\Application\chrome.exe"
        if (Test-Path -LiteralPath $exe) { return $exe }
    }
}

# Keep a fallback Node distribution separate from system installations and version managers.
$nodeDir = "$env:LOCALAPPDATA\DeskSignal\tools\node-v24-win-x64"
if (Test-Path "$nodeDir\npm.cmd") { $env:Path = "$nodeDir;$env:Path" }

switch ($Action) {
    setup {
        . "$PSScriptRoot\setup-windows.ps1"
        Invoke-Checked npm.cmd ci
        Invoke-Checked npm.cmd ci --prefix ui
        Invoke-Checked npm.cmd ci --prefix sms-web-helper/page
        Invoke-Checked cargo.exe fetch --locked --target $env:CARGO_BUILD_TARGET
        Invoke-Checked dotnet.exe restore sms-web-helper/DeskSignal.Messages.slnx
        Write-Host 'Setup complete. Run build.bat, test.bat or run.bat.'
    }
    build {
        $outputDir = Join-Path $env:CARGO_TARGET_DIR "$env:CARGO_BUILD_TARGET\release"

        New-Item -ItemType Directory -Force -Path $env:CARGO_TARGET_DIR | Out-Null

        # Hold an exclusive handle for the lifetime of this build process.
        try {
            $lock = [IO.File]::Open("$env:CARGO_TARGET_DIR\windows-build.lock", 'OpenOrCreate', 'ReadWrite', 'None')
        } catch [IO.IOException] {
            throw "Cannot acquire the build lock. Check for another build. $($_.Exception.Message)"
        }
        Stop-LocalApp $outputDir

        # Rewriting ui/dist makes Cargo recompile the embedded UI even when nothing changed.
        $ui = @(Get-BuildFiles ui) + (node.exe --version)
        $ui += Get-ChildItem Env:VITE_*, Env:NODE_ENV -ErrorAction SilentlyContinue |
            Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }
        Invoke-IncrementalBuild 'UI' $ui @('ui/dist') {
            Invoke-Checked npm.cmd run build --prefix ui
        }
        Invoke-Checked npm.cmd run build '--' --config scripts/tauri-prebuilt-ui.json --target $env:CARGO_BUILD_TARGET --no-bundle '--' --locked
        if (!(Test-Path "$outputDir/desksignal.exe")) { throw "Missing $outputDir/desksignal.exe." }

        $helper = @(Get-BuildFiles sms-web-helper) + (dotnet.exe --version)
        # dotnet test --no-build relies on the generated Test SDK imports for discovery.
        $outputs = @(
            "$outputDir/desksignal-messages.exe"
            'sms-web-helper/*/*/bin/Release'
            'sms-web-helper/tests/Tests/obj/*.nuget.g.*'
            'sms-web-helper/tests/Tests/obj/project.assets.json'
        )
        Invoke-IncrementalBuild 'Messages' $helper $outputs {
            Invoke-Checked dotnet.exe build sms-web-helper/DeskSignal.Messages.slnx -c Release
            Invoke-Checked dotnet.exe publish sms-web-helper/src/Helper -c Release -r win-x64 --self-contained true `
                /p:PublishSingleFile=true /p:IncludeNativeLibrariesForSelfExtract=true /p:DebugType=none `
                -o sms-web-helper/dist/desksignal-messages
            Copy-Item sms-web-helper/dist/desksignal-messages/desksignal-messages.exe $outputDir
        }
    }
    test {
        Invoke-Checked cargo.exe test --locked --package desksignal-core
        Invoke-Checked dotnet.exe test sms-web-helper/tests/Tests -c Release --no-build
        $env:CHROME_PATH = Find-Chrome
        Invoke-Checked node.exe --test ui/test/desktop.test.js
        Invoke-Checked npm.cmd test --prefix sms-web-helper/page
    }
}
