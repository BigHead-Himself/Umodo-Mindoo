# Mindoo AI2: opens a recodoo (the task file) in a new, visible Claude Code chat named after it.
#
# mindoo.exe (rust\src\ai2.rs) runs this in a new tab of the Windows Terminal window with the most tabs: for
# start-ai2.cmd in each recodoo folder (O:\Mindoos\<PROJECT>[_<PROJECT>...]__<name>, `mindoo.exe ai2 <folder>`), and by itself after a
# recodoo session sent with the menu's right-click on Send:
#   wt -w 0 nt -p "PowerShell 7" -d <cwd from recodoo.json, or ai2_default_cwd: chat_start> pwsh -NoExit -File ai2.ps1 <recodoo folder>
# It loads the PowerShell profile (claude-c / claude-b, ~\.claude-accounts.ps1), so the chat is an ordinary one
# of the user's: a C<N>/B<N> tab, in /resume, named <name> (--name). The account: the one with the most usage
# left (as the hidden chats choose it). The prompt: the recodoo itself (front matter off, screenshot links made
# absolute), or a pointer to it when it is too long for a command line.
param([Parameter(Mandatory)][string]$Folder)

$Folder = (Resolve-Path -LiteralPath $Folder).Path
$j = Get-Content -LiteralPath (Join-Path $Folder 'recodoo.json') -Raw | ConvertFrom-Json
$md = Join-Path $Folder $j.file

function Get-UsageLeft([string]$Account) {
    try { $u = Get-Content (Join-Path $HOME ".claude-$Account\usage\latest.json") -Raw -ErrorAction Stop | ConvertFrom-Json }
    catch { return -1 }
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $used = 0.0
    foreach ($w in 'five_hour', 'seven_day') {
        $x = $u.$w
        if ($x -and $null -ne $x.used_percentage -and [double]$x.resets_at -gt $now) { $used = [Math]::Max($used, [double]$x.used_percentage) }
    }
    return 100 - $used
}
$acc = if ((Get-UsageLeft 'b') -gt (Get-UsageLeft 'c')) { 'b' } else { 'c' }

# [recodoo] ai2_model / ai2_effort in config.ini (one folder up; empty: the account's own default model and effort)
function Get-RecodooSetting([string]$Key) {
    # the user's own user.ini first (%APPDATA%\Mindoo, outside Mindoo's folder), then config.ini
    $userIni = if ($env:MINDOO_USER_INI) { $env:MINDOO_USER_INI } else { Join-Path $env:APPDATA 'Mindoo\user.ini' }
    foreach ($ini in @($userIni, (Join-Path (Split-Path $PSScriptRoot) 'config.ini'))) {
        $sec = ''
        foreach ($l in (Get-Content -LiteralPath $ini -Encoding utf8 -ErrorAction SilentlyContinue)) {
            if ($l -match '^\s*\[(.+?)\]\s*$') { $sec = $Matches[1]; continue }
            if ($sec -eq 'recodoo' -and $l -match "^\s*$Key\s*=\s*([^;]*?)\s*(;.*)?$" -and $Matches[1]) { return $Matches[1] }
        }
    }
    return ''
}
$extra = @()
# recodoo.json's ai2_model / ai2_effort first (the menu's choice for this recodoo, 2026-12-01)
$m = if ($j.ai2_model) { $j.ai2_model } else { Get-RecodooSetting 'ai2_model' }; if ($m) { $extra += '--model', $m }
$e = if ($j.ai2_effort) { $j.ai2_effort } else { Get-RecodooSetting 'ai2_effort' }; if ($e) { $extra += '--effort', $e }

$text = Get-Content -LiteralPath $md -Raw
$text = $text -replace '(?s)\A---\r?\n.*?\r?\n---\r?\n\s*', ''
$shots = (Join-Path $Folder 'screenshots') -replace '\\', '/'
$text = $text.Replace('](screenshots/', "]($shots/")
$header = "This is recodoo $('{0:d5}' -f [int]$j.recodoo) ($md): a task I recorded with Mindoo (my voice, screen and actions), " +
          "written up by another AI (AI1). Please carry it out. Its screenshots are in $($Folder)\screenshots (the links below " +
          "point there; open the ones that matter with Read). The raw recording ($($j.raw)) has timeline.md and transcript.md if you need more context."
if (@($j.projects).Count -gt 1) { $header += " It works on several of my projects: $(@($j.projects) -join ', ')." }
$prompt = "$header`n`n$text"
if ($prompt.Length -gt 24000) {
    $prompt = "$header`n`nThe recodoo is long: read $md first, then carry it out."
}
# The user's trigger words AI1 heard (user.ini [trigger <key>]): the prompt starts with the first one's command (a
# slash command takes the rest of the prompt as its arguments); any others are named in it.
$commands = @($j.commands | Where-Object { $_ })
if ($commands.Count -gt 1) { $prompt = "$($prompt.TrimEnd())`n`nAlso said for this task: $(($commands | Select-Object -Skip 1) -join ', ')" }
if ($commands.Count -gt 0) { $prompt = "$($commands[0]) $prompt" }
# Where the chat starts: the folder AI1 named (recodoo.json's cwd), or with [recodoo] chat_start=default_cwd always
# ai2_default_cwd (every recodoo chat is then in /resume from that one folder), the prompt naming the folder to work in.
$start = $j.cwd
if ((Get-RecodooSetting 'chat_start') -eq 'default_cwd') {
    $d = Get-RecodooSetting 'ai2_default_cwd'
    if (-not $d) { $d = $HOME }
    if (Test-Path -LiteralPath $d) { $start = $d }
}
if ($j.cwd -and $start -ne $j.cwd -and (Test-Path -LiteralPath $j.cwd)) {
    $prompt = "$($prompt.TrimEnd())`n`nThe folder to work in: $($j.cwd) (this chat was started in $start)."
}
# The user's own words for the end of the prompt (user.ini [recodoo] chat_words, e.g. a hook's trigger word)
if ($j.chat_words) { $prompt = "$($prompt.TrimEnd())`n`n$($j.chat_words)" }
if ($start -and (Test-Path -LiteralPath $start)) { Set-Location -LiteralPath $start }
Write-Host "Recodoo $('{0:d5}' -f [int]$j.recodoo): $($j.title) -> claude-$acc $($extra -join ' '), chat '$($j.name)'" -ForegroundColor DarkGray
& "claude-$acc" @extra --name $j.name $prompt
