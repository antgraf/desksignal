#Requires -Version 7.5
# Offline design-fixture checks. No plugin process, account or network required.
$ErrorActionPreference = 'Stop'
$manifest = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'manifest.schema.json')
$frames = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'frames.schema.json')
$schema = ConvertFrom-Json -AsHashtable -InputObject $frames
$script:checks = 0

function Assert-PluginExample($Value, [string]$Contract, [bool]$Expected = $true) {
    $json = ConvertTo-Json -InputObject $Value -Depth 50 -Compress
    $valid = Test-Json -Json $json -Schema $Contract -ErrorAction SilentlyContinue
    if ($valid -ne $Expected) { throw "Unexpected validation result for $json" }
    $script:checks++
}

function Assert-PluginPayload($Value, [string]$Name, [bool]$Expected = $true) {
    $contract = @{
        '$schema' = $schema.'$schema'
        '$defs' = $schema.'$defs'
        '$ref' = '#/$defs/' + $Name
    } | ConvertTo-Json -Depth 50 -Compress
    Assert-PluginExample $Value $contract $Expected
}

foreach ($file in 'google-messages.json','team-chat.json') {
    $package = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot "examples/$file") |
        ConvertFrom-Json -AsHashtable -DateKind String
    Assert-PluginExample $package $manifest
    $package.entry = '../other.exe'
    Assert-PluginExample $package $manifest $false
}

$lines = @(Get-Content -LiteralPath (Join-Path $PSScriptRoot 'examples/session.jsonl') |
    ForEach-Object { ConvertFrom-Json -AsHashtable -InputObject $_ -DateKind String })
if ($lines.Count -ne 14) { throw 'Update the session fixture assertions.' }
foreach ($frame in $lines) { Assert-PluginExample $frame $frames }
Assert-PluginPayload $lines[0] hello
Assert-PluginPayload $lines[1] helloReply
Assert-PluginPayload $lines[3].result status
Assert-PluginPayload $lines[4] incoming
Assert-PluginPayload $lines[5].params list
Assert-PluginPayload $lines[6].result conversations
Assert-PluginPayload $lines[7].params read
Assert-PluginPayload $lines[8].result messages
Assert-PluginPayload $lines[9].params send
Assert-PluginPayload $lines[10].result receipt
Assert-PluginPayload $lines[11] state
Assert-PluginPayload @{ session = 's1'; accountId = 'a1' } target
Assert-PluginPayload @{ session = 's1' } target $false
Assert-PluginPayload @{ event = 'state'; state = 'ready' } state $false
Assert-PluginPayload @{ state = 'ready' } status $false
Assert-PluginPayload $lines[13].result status

Assert-PluginExample @{ id = 1; result = @{}; error = @{code = 'invalid'} } $frames $false
Assert-PluginExample @{ id = 1; event = 'state'; state = 'ready' } $frames $false
Assert-PluginExample @{ id = 99; error = @{code = 'future_error'} } $frames
$lines[7].params.limit = 101
Assert-PluginPayload $lines[7].params read $false
$lines[9].params.Remove('session')
Assert-PluginPayload $lines[9].params send $false
$lines[4].Remove('eventId')
Assert-PluginPayload $lines[4] incoming $false
Write-Output "$script:checks structural checks passed."
