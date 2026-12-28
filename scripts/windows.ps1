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
        Write-Host 'Setup complete. Run build.bat, test.bat or start.bat.'
    }
    build {
        $outputDir = "target/$env:CARGO_BUILD_TARGET/release"
        Invoke-Checked npm.cmd run build '--' --target $env:CARGO_BUILD_TARGET --no-bundle '--' --locked
        if (!(Test-Path "$outputDir/desksignal.exe")) { throw "Missing $outputDir/desksignal.exe." }
        Invoke-Checked dotnet.exe build sms-web-helper/DeskSignal.Messages.slnx -c Release
        Invoke-Checked dotnet.exe publish sms-web-helper/src/Helper -c Release -r win-x64 --self-contained true `
            /p:PublishSingleFile=true /p:IncludeNativeLibrariesForSelfExtract=true /p:DebugType=none `
            -o sms-web-helper/dist/desksignal-messages
        Copy-Item sms-web-helper/dist/desksignal-messages/desksignal-messages.exe $outputDir/
    }
    test {
        Invoke-Checked cargo.exe test --locked --package desksignal-core
        Invoke-Checked dotnet.exe test sms-web-helper/tests/Tests -c Release --no-build
        $env:CHROME_PATH = Find-Chrome
        Invoke-Checked npm.cmd test --prefix ui
        Invoke-Checked npm.cmd test --prefix sms-web-helper/page
    }
}
