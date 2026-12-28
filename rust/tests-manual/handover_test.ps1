# A recodoo from AI1 to a chat that takes it over, without a chat and without an AI: `mindoo process` on a made-up session
# with a claude.exe of the test's own (it only writes AI1's two files), then `mindoo recodoo`. What the clipboard holds and
# the recodoo's _.recodoo are looked at. Everything is in a new folder in %TEMP%, deleted at the end; the clipboard's text is
# put back (with something else on it, the test doesn't run).
#   pwsh -NoProfile -File handover_test.ps1 [mindoo.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\mindoo.exe'))
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Exe = (Resolve-Path $Exe).Path
Add-Type -AssemblyName System.Windows.Forms
$had = Get-Clipboard -Raw
if ($null -eq $had -and [Windows.Forms.Clipboard]::GetDataObject().GetFormats().Count) { Write-Host 'SKIPPED: the clipboard holds something else than text'; exit 0 }
$dir = Join-Path ([IO.Path]::GetTempPath()) "mindoo-handover-test-$PID"
$raw = Join-Path $dir 'raw\2026-12-26__10-12-03-120'
$root = Join-Path $dir 'root'
$null = New-Item -ItemType Directory -Force $raw, (Join-Path $raw 'voice'), (Join-Path $raw 'frames'), (Join-Path $dir 'work'), (Join-Path $dir 'state'), (Join-Path $dir 'bin'), $root
$slash = { param($p) $p -replace '\\', '/' }
$write = { param($path, $what) $what | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath $path -Encoding utf8NoBOM }
foreach ($d in 'prompts', 'scripts') { Copy-Item (Join-Path $repo $d) $root -Recurse }
Copy-Item (Join-Path $repo 'ai1-settings.json') $root

$rs = Join-Path $dir 'claude.rs'
Set-Content $rs @"
fn main() {
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).unwrap();
    std::fs::write("recodoo.md", "# Rounder corners\n\nDo it.\n").unwrap();
    std::fs::write("_.recodoo", r#"{"umodo": "recodoo/1", "title": "Rounder corners", "summary": "Rounder.", "places": [{"title": "Core", "folder": "$(& $slash (Join-Path $dir 'work'))"}], "mindoo:name": "round-corners", "mindoo:triggers": ["plan"]}"#).unwrap();
    println!(r#"{{"is_error": false, "num_turns": 1, "result": "ok"}}"#);
}
"@
& (Join-Path $HOME '.cargo\bin\rustc.exe') -o (Join-Path $dir 'bin\claude.exe') $rs
& $write (Join-Path $dir 'settings.json') @{
    umodo = 'settings/1'; of = 'mindoo'
    set   = @{
        'recodoo/folder' = & $slash (Join-Path $dir 'recodoos'); 'recodoo/raw-folder' = & $slash (Join-Path $dir 'raw'); 'recodoo/chat-words' = 'the last words'
        projects = @(@{ project = 'Core'; about = 'the core' })
        triggers = @(@{ trigger = 'plan'; said = @('make a plan'); means = 'A plan first.'; command = '/plan' })
    }
}
& $write (Join-Path $raw '_.recodoo') @{
    umodo = 'recodoo/1'; id = '2026-12-26__10-12-03-120'; from = '2026-12-26T09:12:03.12Z'; to = '2026-12-26T09:14:00Z'
    places = @(@{ title = 'Core' }); ai = @(@{ does = 'write the task'; model = 'opus'; effort = 'high' }, @{ does = 'do the task'; model = 'sonnet'; effort = 'max' })
}
# Words and timeline there already: only AI1 and what follows runs
Set-Content (Join-Path $raw 'words.tcore') '{"umodo":"track/1"}'
Set-Content (Join-Path $raw 'timeline.md') '# Timeline'

$fails = 0
function Expect([bool]$Is, [string]$What) { if (-not $Is) { $script:fails++; Write-Host "FAIL: $What" -ForegroundColor Red } }
$env:MINDOO_ROOT = $root
$env:MINDOO_SETTINGS = Join-Path $dir 'settings.json'
$env:S2T_STATE = Join-Path $dir 'state'
$env:PATH = "$(Join-Path $dir 'bin');$env:PATH"
try {
    & $Exe process $raw | Out-String | Write-Host
    $folder = Join-Path $dir 'recodoos\Core__round-corners'
    if (-not (Test-Path -LiteralPath $folder)) { Get-Content (Join-Path $raw 'process.log') | Write-Host }
    $says = { (Get-Content -Raw -LiteralPath (Join-Path $folder '_.recodoo') | ConvertFrom-Json).'mindoo:ai2' }
    Expect ((Get-Clipboard -Raw) -eq 'recodoo-Core__round-corners') "the clipboard: $(Get-Clipboard -Raw)"
    Expect ((& $says) -eq 'waits') "it waits: $(& $says)"
    Write-Host (Get-Content -Raw (Get-ChildItem (Join-Path $dir 'state\notify-*.json') | Select-Object -Last 1))
    $list = & $Exe recodoo | Out-String
    Expect ($list.Trim() -eq "recodoo-Core__round-corners`trecodoo 00001`tRounder corners") "the list: $list"
    $told = & $Exe recodoo recodoo-Core__round-corners | Out-String
    Write-Host $told
    foreach ($line in "task: $folder\recodoo-00001.md", 'title: Rounder corners', "work-folder: $(Join-Path $dir 'work')", 'command: /plan', 'last-words: the last words') {
        Expect ($told.Contains($line)) "what the chat is told: $line"
    }
    Expect (-not $told.Contains('already:')) 'the first time'
    Expect ((& $says) -eq 'taken') "taken: $(& $says)"
    Expect ((& $Exe recodoo 1 | Out-String).Contains('already: taken 20')) 'the second time, by its number'
    Expect ((& $Exe recodoo | Out-String).Trim() -eq 'no recodoo waits for AI2') 'none waits any more'
    & $Exe recodoo something else | Out-Null
    Expect ($LASTEXITCODE -eq 1) "none is like that: $LASTEXITCODE"
}
finally {
    if ($had) { Set-Clipboard -Value $had } else { Set-Clipboard -Value $null }
    Remove-Item -LiteralPath $dir -Recurse -Force
}
Write-Host $(if ($fails) { "$fails FAILED" } else { 'PASS' })
exit $fails
