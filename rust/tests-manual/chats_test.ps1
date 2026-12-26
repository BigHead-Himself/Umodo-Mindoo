# What the visible chats are started with, without starting one: AI1's files for a made-up session, `mindoo process --file`
# (which makes the recodoo's folder), then scripts\ai2.ps1 and scripts\ai1.ps1 with a claude-b / claude-c that only say what
# they were given. Everything is in a new folder in %TEMP%, deleted at the end.
#   pwsh -NoProfile -File chats_test.ps1 [mindoo.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\mindoo.exe'))
$ErrorActionPreference = 'Stop'
$scripts = (Resolve-Path (Join-Path $PSScriptRoot '..\..\scripts')).Path
$Exe = (Resolve-Path $Exe).Path
$dir = Join-Path ([IO.Path]::GetTempPath()) "mindoo-chats-$PID"
$raw = Join-Path $dir 'raw\2026-12-26__10-12-03-120'
$work = Join-Path $dir 'some work'
$null = New-Item -ItemType Directory -Force (Join-Path $raw 'recodoo'), (Join-Path $raw 'frames'), $work, (Join-Path $dir 'state')
$slash = { param($p) $p -replace '\\', '/' }
$write = { param($path, $what) $what | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath $path -Encoding utf8NoBOM }

& $write (Join-Path $dir 'settings.json') @{
    umodo = 'settings/1'; of = 'mindoo'
    set   = @{
        'recodoo/folder' = & $slash $dir; 'recodoo/default-folder' = & $slash $dir; 'recodoo/chat-start' = 'default-folder'; 'recodoo/chat-words' = 'the last words'
        projects = @(@{ project = 'Core'; about = 'the core' }, @{ project = 'Notes' })
        triggers = @(@{ trigger = 'plan'; said = @('make a plan'); means = 'A plan first.'; command = '/plan' })
    }
}
& $write (Join-Path $raw '_.recodoo') @{
    umodo = 'recodoo/1'; id = '2026-12-26__10-12-03-120'; from = '2026-12-26T09:12:03.12Z'; to = '2026-12-26T09:14:00Z'
    places = @(@{ title = 'Core' }, @{}); ai = @(@{ does = 'write the task'; model = 'opus'; effort = 'high' }, @{ does = 'do the task'; model = 'sonnet'; effort = 'max' })
    'mindoo:chat' = @{ account = 'b'; model = 'opus'; effort = 'high'; name = 'round-corners'; 'prompt-file' = & $slash (Join-Path $raw 'ai1-prompt.md'); 'out-dir' = & $slash $dir; 'chat-words' = 'the last words' }
}
Set-Content (Join-Path $raw 'ai1-prompt.md') "You are AI1.`n" -NoNewline
Set-Content (Join-Path $raw 'frames\f0001.jpg') 'a picture'
Set-Content (Join-Path $raw 'recodoo\recodoo.md') "# Rounder corners`n`nDo it.`n`n![the corner](frames/f0001.jpg)`n"
& $write (Join-Path $raw 'recodoo\_.recodoo') @{
    umodo = 'recodoo/1'; title = 'Rounder corners'; summary = 'Rounder.'; places = @(@{ title = 'core'; folder = $work }, @{ title = 'NOTES' })
    'mindoo:name' = 'round-corners'; 'mindoo:triggers' = @('plan')
}

$fails = 0
function Expect([bool]$Is, [string]$What) { if (-not $Is) { $script:fails++; Write-Host "FAIL: $What" -ForegroundColor Red } }
function claude-b { $global:MindooGiven = @('b') + $args }
function claude-c { $global:MindooGiven = @('c') + $args }
$env:MINDOO_SETTINGS = Join-Path $dir 'settings.json'
$env:S2T_STATE = Join-Path $dir 'state'
$here = Get-Location
try {
    $said = & $Exe process --file $raw | Out-String
    Write-Host $said
    $folder = Join-Path $dir 'Core_Notes__round-corners'
    Expect (Test-Path -LiteralPath (Join-Path $folder '_.recodoo')) 'the folder of the recodoo'
    Write-Host (Get-Content -Raw -LiteralPath (Join-Path $folder '_.recodoo'))
    & (Join-Path $scripts 'ai2.ps1') $folder $dir
    $text = $MindooGiven[-1]
    Expect (($MindooGiven[1..6] -join ' ') -eq '--model sonnet --effort max --name round-corners') "the switches: $($MindooGiven[0..6] -join ' ')"
    Expect ($text.StartsWith('/plan This is recodoo 00001 (')) 'the command and the header'
    Expect ($text.Contains("](" + (& $slash $folder) + '/screenshots/f0001.jpg)')) 'the whole path of the picture'
    Expect ($text.Contains('several of my projects: Core, Notes.')) 'the projects'
    Expect ($text.Contains("The folder to work in: $work (this chat was started in $dir).")) 'the folder to work in'
    Expect ($text.EndsWith('the last words')) 'the last words'
    Expect ((Get-Location).Path -eq $dir) 'where it starts'
    & (Join-Path $scripts 'ai1.ps1') $raw $work
    Expect (($MindooGiven[0..8] -join ' ') -eq "b --model opus --effort high --add-dir $(& $slash $dir) --name round-corners") "AI1's switches: $($MindooGiven[0..8] -join ' ')"
    Expect ($MindooGiven[-1] -eq "You are AI1.`n`nthe last words") "AI1's prompt"
    Expect ((Get-Location).Path -eq $work) 'where AI1 starts'
}
finally {
    Set-Location $here
    Remove-Item -LiteralPath $dir -Recurse -Force
}
Write-Host $(if ($fails) { "$fails FAILED" } else { 'PASS' })
exit $fails
