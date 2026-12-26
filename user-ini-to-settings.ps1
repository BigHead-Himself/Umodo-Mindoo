# Takes over the settings of a Mindoo from before Umodo's file formats (2026-12-26), once: user.ini -> settings.json.
# install.ps1 runs it when there is a user.ini and no settings.json yet. user.ini stays as it is; nothing reads it any more.
#   pwsh -File user-ini-to-settings.ps1 <user.ini> <settings.json>
param([Parameter(Mandatory)][string]$Ini, [Parameter(Mandatory)][string]$Json)
$ErrorActionPreference = 'Stop'

# Every setting as it comes: which there are, and whether one is a number, a list, or yes or no.
$comes = (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'rust\src\settings.json') -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable).set
$renamed = @{
    'speech2text-claude/max-minutes' = 'chats/max-minutes'; 'speech2text-claude/ready-chats' = 'chats/ready'
    'speech2text-claude/chat-max-age-minutes' = 'chats/max-age-minutes'
    'recodoo/out-dir' = 'recodoo/folder'; 'recodoo/raw-dir' = 'recodoo/raw-folder'; 'recodoo/staging-dir' = 'recodoo/staging-folder'
    'recodoo/ai2-default-cwd' = 'recodoo/default-folder'; 'github/pause-s' = 'github/pause-seconds'
}

$sections = [ordered]@{ '' = [ordered]@{} }
$section = ''
foreach ($line in Get-Content -LiteralPath $Ini -Encoding utf8) {
    $line = $line.Trim()
    if (-not $line -or $line -match '^[;#]') { continue }
    if ($line -match '^\[(.+)\]$') {
        $section = $Matches[1].Trim()
        if (-not $sections.Contains($section)) { $sections[$section] = [ordered]@{} }
        continue
    }
    $key, $value = $line -split '=', 2
    if ($null -ne $value) { $sections[$section][$key.Trim()] = ($value -split '[ \t];', 2)[0].Trim() }
}

function Get-List([string]$Text) { @($Text -split ',' | ForEach-Object Trim | Where-Object { $_ }) }
function Get-Yes([string]$Text) { $Text -in 'on', 'yes', 'true', '1' }

$set = [ordered]@{}
$projects = @(); $abouts = @{}; $triggers = @(); $repositories = @(); $left = @()
foreach ($section in $sections.Keys) {
    $keys = $sections[$section]
    if ($section -match '^project\s+(.+)$') {
        $abouts[$Matches[1]] = $keys['about']
    }
    elseif ($section -match '^trigger\s+(.+)$') {
        $trigger = [ordered]@{ trigger = $Matches[1] }
        if ($keys['said']) { $trigger['said'] = Get-List $keys['said'] }
        foreach ($k in 'means', 'command') { if ($keys[$k]) { $trigger[$k] = $keys[$k] } }
        $triggers += $trigger
    }
    elseif ($section -match '^repo\s+(.+)$') {
        $repository = [ordered]@{ repository = $Matches[1] }
        if ($keys['project']) { $repository['project'] = $keys['project'] }
        if ($keys['path']) { $repository['folder'] = $keys['path'] -replace '\\', '/' }
        if ($keys['issues'] -in 'ask', 'review') { $repository['issues'] = 'ask' }
        elseif ($keys['issues'] -in 'off', 'no', 'false', '0') { $repository['issues'] = $false }
        $repositories += $repository
    }
    else {
        foreach ($k in $keys.Keys) {
            $value = $keys[$k]
            if (-not $value) { continue }
            $name = "$section/$k" -replace '_', '-'
            if ($renamed[$name]) { $name = $renamed[$name] }
            if ($name -eq 'recodoo/projects') { $projects = Get-List $value }
            elseif ($name -eq 'recodoo/chat-start') { $set[$name] = if ($value -eq 'default_cwd') { 'default-folder' } else { 'project' } }
            elseif (-not $comes.ContainsKey($name)) { $left += $name }
            elseif ($name -like '*folder') { $set[$name] = $value -replace '\\', '/' }
            elseif ($comes[$name] -is [bool]) { $set[$name] = Get-Yes $value }
            elseif ($comes[$name] -is [string]) { $set[$name] = $value }
            elseif ($comes[$name] -is [array]) { $set[$name] = Get-List $value }
            else { $set[$name] = [double]::Parse($value, [cultureinfo]::InvariantCulture); if ($set[$name] % 1 -eq 0) { $set[$name] = [long]$set[$name] } }
        }
    }
}
$projects = @(foreach ($p in $projects | Where-Object { $_ -ne 'UNKW' }) {
    $project = [ordered]@{ project = $p }
    if ($abouts[$p]) { $project['about'] = $abouts[$p] }
    $project
})
$left += $abouts.Keys | Where-Object { $_ -notin $projects.project } | ForEach-Object { "project $_ (not in the list of projects)" }
if ($projects) { $set['projects'] = $projects }
if ($triggers) { $set['triggers'] = $triggers }
if ($repositories) { $set['repositories'] = $repositories }

[ordered]@{ umodo = 'settings/1'; of = 'mindoo'; set = $set } | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath $Json -Encoding utf8NoBOM
Write-Host "settings taken over from $Ini into $Json"
if ($left) { Write-Host "not taken over, since Mindoo has no such setting any more: $($left -join ', ')" }
