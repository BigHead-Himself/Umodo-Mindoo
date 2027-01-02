# Mindoo AI2: opens a recodoo (the task file) in a new, visible Claude Code chat named after it.
#
# mindoo.exe (rust\src\ai2.rs) runs this in a new tab of the Windows Terminal window with the most tabs: for
# start-ai2.cmd in each recodoo folder (O:\Mindoos\<PROJECT>[_<PROJECT>...]__<name>, `mindoo.exe ai2 <folder>`), for the
# menu's list of recodoos that wait for AI2, and by itself after a recodoo session with the menu's "AI2 at once" button on:
#   wt -w 0 nt -p "PowerShell 7" -d <start> pwsh -NoExit -File ai2.ps1 <recodoo folder> <start> [<account>]
# <start>: the folder to work in, or with the setting recodoo/chat-start "default-folder" always the one of
# recodoo/default-folder (every recodoo chat is then in /resume from that one folder); the prompt then names the folder to
# work in. Everything else is in the recodoo's file, _.recodoo (Umodo's format recodoo/1).
# It loads the PowerShell profile (claude-c / claude-b, ~\.claude-accounts.ps1), so the chat is an ordinary one
# of the user's: a C<N>/B<N> tab, in /resume, named <name> (--name). The account: the one with the most usage
# left (as the hidden chats choose it). The prompt: the recodoo itself (screenshot links made absolute), or a pointer to
# it when it is too long for a command line. A chat that is open already gets the same from `mindoo.exe recodoo <which>`
# (rust\src\handover.rs, skills\recodoo): what is added to the prompt here belongs there too.
# <account>: the one that mindoo.exe has asked, and that answered; without it, the one with the most usage left by what the
# status line wrote down.
param([Parameter(Mandatory)][string]$Folder, [string]$Start, [string]$Account)

$Folder = (Resolve-Path -LiteralPath $Folder).Path
$j = Get-Content -LiteralPath (Join-Path $Folder '_.recodoo') -Raw -Encoding utf8 | ConvertFrom-Json
$md = Join-Path $Folder $j.task
$name = if ($j.'mindoo:name') { $j.'mindoo:name' } else { $j.id }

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
$acc = if ($Account -in 'b', 'c') { $Account } elseif ((Get-UsageLeft 'b') -gt (Get-UsageLeft 'c')) { 'b' } else { 'c' }

# The model and effort of the AI that does the task (none: the account's own defaults)
$ai = $j.ai | Where-Object { $_.does -like '*do the task' } | Select-Object -First 1
$extra = @()
if ($ai.model) { $extra += '--model', $ai.model }
if ($ai.effort) { $extra += '--effort', $ai.effort }

$text = Get-Content -LiteralPath $md -Raw -Encoding utf8
$shots = (Join-Path $Folder 'screenshots') -replace '\\', '/'
$text = $text.Replace('](screenshots/', "]($shots/")
$header = "This is $($j.id -replace '-', ' ') ($md): a task I recorded with Mindoo (my voice, screen and actions), " +
          "written up by another AI (AI1). Please carry it out. Its screenshots are in $($Folder)\screenshots (the links below " +
          "point there; open the ones that matter with Read). The raw recording ($($j.'mindoo:raw')) has timeline.md and transcript.md if you need more context."
$projects = @($j.places.title | Where-Object { $_ } | Select-Object -Unique)
if ($projects.Count -gt 1) { $header += " It works on several of my projects: $($projects -join ', ')." }
$prompt = "$header`n`n$text"
if ($prompt.Length -gt 24000) {
    $prompt = "$header`n`nThe recodoo is long: read $md first, then carry it out."
}
# The commands of the user's trigger words that AI1 heard (the setting triggers): the prompt starts with the first one's
# command (a slash command takes the rest of the prompt as its arguments); any others are named in it.
$commands = @($j.commands | Where-Object { $_ })
if ($commands.Count -gt 1) { $prompt = "$($prompt.TrimEnd())`n`nAlso said for this task: $(($commands | Select-Object -Skip 1) -join ', ')" }
if ($commands.Count -gt 0) { $prompt = "$($commands[0]) $prompt" }

$work = $j.places.folder | Where-Object { $_ } | Select-Object -First 1
if ($work -and (Test-Path -LiteralPath $work)) { $work = (Resolve-Path -LiteralPath $work).Path } else { $work = '' }
if ($Start -and (Test-Path -LiteralPath $Start)) { $Start = (Resolve-Path -LiteralPath $Start).Path } else { $Start = $work }
if ($work -and $Start -ne $work) {
    $prompt = "$($prompt.TrimEnd())`n`nThe folder to work in: $work (this chat was started in $Start)."
}
# The user's own words for the end of the prompt (the setting recodoo/chat-words, e.g. a hook's trigger word)
if ($j.'mindoo:chat-words') { $prompt = "$($prompt.TrimEnd())`n`n$($j.'mindoo:chat-words')" }
if ($Start) { Set-Location -LiteralPath $Start }
Write-Host "$($j.id): $($j.title) -> claude-$acc $($extra -join ' '), chat '$name'" -ForegroundColor DarkGray
& "claude-$acc" @extra --name $name $prompt
