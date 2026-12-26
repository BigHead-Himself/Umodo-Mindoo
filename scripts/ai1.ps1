# Mindoo single-stage AI1 (the menu's Dual Stage switch off, 2026-12-02): a recodoo session handled by ONE visible
# Claude Code chat, which writes the recodoo (as the hidden AI1 does), files it (`mindoo.exe process --file <raw>`)
# and then carries it out itself (no AI2).
#
# mindoo.exe (rust\src\process.rs, start_single) runs this in a new tab of the Windows Terminal window with the most
# tabs, as AI2's (rust\src\ai2.rs, open_tab):
#   wt -w 0 nt -p "PowerShell 7" -d <start> pwsh -NoExit -File ai1.ps1 <raw session folder> <start>
# The session's file (<raw>\_.recodoo) says under "mindoo:chat" what the chat is to be: the account (the one with the most
# usage left), the model and effort (the menu's AI1 sliders), its name and the prompt's file (<raw>\ai1-prompt.md:
# prompts\recodoo-ai1.md with recodoo-stages.md's single-stage parts). The PowerShell profile is loaded (claude-c /
# claude-b, ~\.claude-accounts.ps1), so it is an ordinary chat of the user's: in /resume, named after the recodoo.
param([Parameter(Mandatory)][string]$Raw, [string]$Start)

$Raw = (Resolve-Path -LiteralPath $Raw).Path
$chat = (Get-Content -LiteralPath (Join-Path $Raw '_.recodoo') -Raw -Encoding utf8 | ConvertFrom-Json).'mindoo:chat'
$acc = if ($chat.account) { $chat.account } else { 'c' }

$extra = @()
if ($chat.model) { $extra += '--model', $chat.model }
if ($chat.effort) { $extra += '--effort', $chat.effort }
# the raw session and the recodoo folders (O:\Mindoos): read and written without a prompt for each folder
if ($chat.'out-dir' -and (Test-Path -LiteralPath $chat.'out-dir')) { $extra += '--add-dir', $chat.'out-dir' }

$file = $chat.'prompt-file'
$prompt = Get-Content -LiteralPath $file -Raw -Encoding utf8
if ($prompt.Length -gt 24000) {
    $prompt = "You are AI1 of my recodoo workflow (Mindoo), with Dual Stage off. Your instructions are long: read $file first, then follow them."
}
# The user's own words for the end of the prompt (the setting recodoo/chat-words, e.g. a hook's trigger word)
if ($chat.'chat-words') { $prompt = "$($prompt.TrimEnd())`n`n$($chat.'chat-words')" }

if ($Start -and (Test-Path -LiteralPath $Start)) { Set-Location -LiteralPath $Start }
Write-Host "Recodoo (single stage): $Raw -> claude-$acc $($extra -join ' '), chat '$($chat.name)'" -ForegroundColor DarkGray
& "claude-$acc" @extra --name $chat.name $prompt
