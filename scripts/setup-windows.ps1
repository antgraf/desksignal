# Dot-sourced by windows.ps1 for setup only.
if (![Environment]::Is64BitProcess -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    throw 'Run setup from a 64-bit shell on x64 Windows.'
}
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

function Install-PackageId($id) {
    if (!(Get-Command winget.exe -ErrorAction SilentlyContinue)) {
        throw "Install or update App Installer from the Microsoft Store, then rerun setup.bat (missing $id)."
    }
    Invoke-Checked winget.exe install --id $id --exact --source winget --silent --accept-source-agreements --accept-package-agreements
}

function Install-Node {
    $base = 'https://nodejs.org/dist/latest-v24.x'
    $sums = (Invoke-WebRequest "$base/SHASUMS256.txt" -UseBasicParsing).Content
    if ($sums -notmatch '(?m)^([a-f0-9]{64})  (node-v24\.[0-9]+\.[0-9]+-win-x64\.zip)\r?$') {
        throw 'Could not locate the Node 24 x64 archive.'
    }
    $hash = $Matches[1]
    $archive = $Matches[2]
    $temp = New-Item -ItemType Directory -Path "$env:TEMP\$([guid]::NewGuid())"
    Invoke-WebRequest "$base/$archive" -UseBasicParsing -OutFile "$temp\node.zip"
    if ((Get-FileHash "$temp\node.zip").Hash -ne $hash) { throw 'Node checksum mismatch.' }
    Expand-Archive "$temp\node.zip" $temp.FullName
    New-Item -ItemType Directory -Force (Split-Path $nodeDir) | Out-Null
    Move-Item -LiteralPath "$temp\$($archive -replace '\.zip$')" -Destination $nodeDir
    Remove-Item -LiteralPath "$temp\node.zip"
    Remove-Item -LiteralPath $temp.FullName
    $env:Path = "$nodeDir;$env:Path"
}

function Test-BuildTools {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (!(Test-Path $vswhere)) { return $false }
    $vc = & $vswhere -products '*' -prerelease -version '[17.0,)' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    return $vc -and (Test-Path "${env:ProgramFiles(x86)}\Windows Kits\10\Lib\*\um\x64\kernel32.lib")
}

if (!(Test-BuildTools)) {
    $installer = "$env:TEMP\vs_BuildTools_$([guid]::NewGuid()).exe"
    Invoke-WebRequest 'https://aka.ms/vs/17/release/vs_BuildTools.exe' -UseBasicParsing -OutFile $installer
    $signature = Get-AuthenticodeSignature $installer
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notlike 'CN=Microsoft Corporation,*') {
        throw 'Invalid Microsoft Build Tools signature.'
    }
    $options = '--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $existing = & $vswhere -latest -products Microsoft.VisualStudio.Product.BuildTools -version '[17.0,18.0)' -property installationPath
        if ($existing) { $options = "modify --installPath `"$existing`" $options" }
    }
    $result = Start-Process $installer -ArgumentList $options -Wait -PassThru -WindowStyle Hidden
    Remove-Item -LiteralPath $installer
    if ($result.ExitCode -eq 3010) { throw 'Restart Windows and rerun setup.bat.' }
    if ($result.ExitCode -ne 0 -or !(Test-BuildTools)) {
        throw "Build Tools setup returned $($result.ExitCode). Check the x64 C++ tools and Windows SDK in Visual Studio Installer."
    }
}

if (!(Get-Command git.exe -ErrorAction SilentlyContinue)) { Install-PackageId Git.Git }
if (!(Get-Command node.exe -ErrorAction SilentlyContinue) -or (node.exe -v) -notmatch '^v24\.' -or
    !(Get-Command npm.cmd -ErrorAction SilentlyContinue)) { Install-Node }

if (!(Get-Command rustup.exe -ErrorAction SilentlyContinue)) { Install-PackageId Rustlang.Rustup }
# The locked crates require Rust 1.92. Keep a compatible stable toolchain unchanged.
if (!(rustup.exe toolchain list | Select-String "^$env:RUSTUP_TOOLCHAIN( |$)") -or
    [version]((rustup.exe run $env:RUSTUP_TOOLCHAIN rustc --version) -split ' ')[1] -lt [version]'1.92') {
    Invoke-Checked rustup.exe toolchain install $env:RUSTUP_TOOLCHAIN --profile minimal --no-self-update
}

if (!(Get-Command dotnet.exe -ErrorAction SilentlyContinue) -or !(dotnet.exe --list-sdks | Select-String '^10\.')) {
    Install-PackageId Microsoft.DotNet.SDK.10
    $env:Path = "$env:ProgramFiles\dotnet;$env:Path"
}

$webview = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$runtime = Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$webview",
    "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$webview" -ErrorAction SilentlyContinue
if (!($runtime.pv -match '^[1-9]')) { Install-PackageId Microsoft.EdgeWebView2Runtime }
if (!(Find-Chrome)) { Install-PackageId Google.Chrome }

# Pick up newly installed tools without requiring a new terminal.
$env:Path += ';' + [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
Invoke-Checked git.exe --version
Invoke-Checked node.exe --version
Invoke-Checked cargo.exe --version
Invoke-Checked dotnet.exe --version
if (!(Find-Chrome)) { throw 'Set CHROME_PATH to chrome.exe, then rerun setup.bat.' }
