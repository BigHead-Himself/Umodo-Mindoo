# Mindoo single-stage AI1 (the menu's Dual Stage switch off, 2026-12-02): a recodoo session handled by ONE visible
# Claude Code chat, which writes the recodoo (as the hidden AI1 does), files it (`mindoo.exe process --file <raw>`)
# and then carries it out itself (no AI2).
#
# mindoo.exe (rust\src\process.rs, start_single) runs this in a new tab of the Windows Terminal window with the most
# tabs, as AI2's (rust\src\ai2.rs, open_tab):
#   wt -w 0 nt -p "PowerShell 7" -d <cwd> pwsh -NoExit -File ai1.ps1 <raw session folder>
# <raw>\ai1-chat.json (written by process.rs) holds the account (the one with the most usage left), the model and
# effort (the menu's AI1 sliders), the chat's name, the folder to start in and the prompt's file (<raw>\ai1-prompt.md:
# prompts\recodoo-ai1.md with recodoo-stages.md's single-stage parts). The PowerShell profile is loaded (claude-c /
# claude-b, ~\.claude-accounts.ps1), so it is an ordinary chat of the user's: in /resume, named after the recodoo.
param([Parameter(Mandatory)][string]$Raw)

$Raw = (Resolve-Path -LiteralPath $Raw).Path
$j = Get-Content -LiteralPath (Join-Path $Raw 'ai1-chat.json') -Raw -Encoding utf8 | ConvertFrom-Json
$acc = if ($j.account) { $j.account } else { 'c' }

$extra = @()
if ($j.model) { $extra += '--model', $j.model }
if ($j.effort) { $extra += '--effort', $j.effort }
# the raw session and the recodoo folders (O:\Mindoos): read and written without a prompt for each folder
if ($j.out_dir -and (Test-Path -LiteralPath $j.out_dir)) { $extra += '--add-dir', $j.out_dir }

$prompt = Get-Content -LiteralPath $j.prompt_file -Raw -Encoding utf8
if ($prompt.Length -gt 24000) {
    $prompt = "You are AI1 of my recodoo workflow (Mindoo), with Dual Stage off. Your instructions are long: read $($j.prompt_file) first, then follow them."
}
# The user's own words for the end of the prompt (user.ini [recodoo] chat_words, e.g. a hook's trigger word)
if ($j.chat_words) { $prompt = "$($prompt.TrimEnd())`n`n$($j.chat_words)" }

if ($j.cwd -and (Test-Path -LiteralPath $j.cwd)) { Set-Location -LiteralPath $j.cwd }
Write-Host "Recodoo (single stage): $Raw -> claude-$acc $($extra -join ' '), chat '$($j.name)'" -ForegroundColor DarkGray
& "claude-$acc" @extra --name $j.name $prompt
