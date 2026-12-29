[CmdletBinding(DefaultParameterSetName='Host')]
param(
    [Parameter(Mandatory,ParameterSetName='Host')][string]$HostDir,
    [Parameter(Mandatory,ParameterSetName='Plugin')][string]$PluginDir
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$dist = New-Item -ItemType Directory -Force -Path "$PSScriptRoot/../dist"
$files = @{}
if ($PluginDir) {
    $manifest = Get-Item "$PSScriptRoot/../sms-web-helper/plugin.json"
    $plugin = Get-Content $manifest -Raw | ConvertFrom-Json
    $name = "DeskSignal-google.messages-$($plugin.release)-win-x64.zip"
    $files["plugins/google.messages/plugin.json"] = $manifest.FullName
    $files["plugins/google.messages/desksignal-messages.exe"] = (Get-Item "$PluginDir/desksignal-messages.exe").FullName
} else {
    $release = (Select-String -Path "$PSScriptRoot/../Cargo.toml" -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
    $name = "DeskSignal-$release-win-x64.zip"
    $files["DeskSignal.exe"] = (Get-Item "$HostDir/desksignal.exe").FullName
}
$dir = if ($PluginDir) { $PluginDir } else { $HostDir }
if (Test-Path "$dir/WebView2Loader.dll") {
    $key = if ($PluginDir) { 'plugins/google.messages/WebView2Loader.dll' } else { 'WebView2Loader.dll' }
    $files[$key] = (Get-Item "$dir/WebView2Loader.dll").FullName
}
$path = Join-Path $dist.FullName $name
$temp = "$path.$([Guid]::NewGuid()).tmp"
$zip = [IO.Compression.ZipFile]::Open($temp, 'Create')
try {
    foreach ($entry in $files.Keys) {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $files[$entry], $entry) | Out-Null
    }
} finally { $zip.Dispose() }
$zip = [IO.Compression.ZipFile]::OpenRead($temp)
try {
    if ($zip.Entries.Count -ne $files.Count) { throw 'Unexpected archive size' }
    foreach ($item in $zip.Entries) {
        if (!$files.ContainsKey($item.FullName) -or !$item.Length) { throw 'Invalid archive entry' }
    }
} finally { $zip.Dispose() }
Move-Item -LiteralPath $temp -Destination $path -Force
Get-FileHash $path
