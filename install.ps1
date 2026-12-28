# Builds Mindoo (release) and installs it in %LOCALAPPDATA%\Umodo\Mindoo (or -Dest / MINDOO_ROOT): bin\mindoo.exe and
# the files it runs with (settings.json and ai1-settings.json for Claude Code, README.md, SETTINGS.md, prompts\, scripts\,
# mod\, python\, skills\). The user's own settings are in %APPDATA%\Mindoo\settings.json (or MINDOO_SETTINGS); those of a Mindoo from
# before 2026-12-26 (user.ini) are taken over there once.
# What Mindoo keeps there itself (state\, out\, state-test\, out-test\, .old\) is left alone. Then it (re)starts the
# daemon so it outlives this shell.
#   pwsh -File install.ps1 [-NoBuild] [-NoStart] [-Dest <folder>]
#   pwsh -File install.ps1 -Beside -Dest <folder>   (one to test with: the Mindoo that runs goes on, and nothing is started)
# The code is in the Umodo-Mindoo repository since 2026-12-03 (checked out in C:\WORKSPACE\UMOD\apps\mindoo);
# until then Mindoo ran from its own folder,
# C:\Users\Anon\speech2text-claude (rust\install.ps1 installed bin\mindoo.exe there).
# The running daemon (whichever folder it runs from: they all own the window class S2T_Daemon) is asked to quit first
# (command 9); its ready chats stay and the new daemon takes them over when they share its state\ folder.
param([switch]$NoBuild, [switch]$NoStart, [switch]$Beside, [string]$Dest)
$ErrorActionPreference = 'Stop'
if ($Beside -and -not $Dest) { throw '-Beside needs -Dest' }
$src = $PSScriptRoot
$rust = Join-Path $src 'rust'
if (-not $Dest) { $Dest = if ($env:MINDOO_ROOT) { $env:MINDOO_ROOT } else { Join-Path $env:LOCALAPPDATA 'Umodo\Mindoo' } }
$bin = Join-Path $Dest 'bin'
if (-not $NoBuild) {
    $env:PATH = "$HOME\.cargo\bin;$env:PATH"
    Push-Location $rust
    try { cargo build --release; if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" } } finally { Pop-Location }
}
$built = Join-Path $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $rust 'target' }) 'release\mindoo.exe'
if (-not (Test-Path $built)) { throw "no build at $built (run without -NoBuild)" }

Add-Type -Namespace M -Name U -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, IntPtr t);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
'@
$h = [M.U]::FindWindowW('S2T_Daemon', [IntPtr]::Zero)
if (-not $Beside -and $h -ne [IntPtr]::Zero) {
    [void][M.U]::PostMessageW($h, 0x8531, [IntPtr]9, [IntPtr]::Zero)
    for ($i = 0; $i -lt 50 -and [M.U]::FindWindowW('S2T_Daemon', [IntPtr]::Zero) -ne [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100 }
}
# Only a daemon left over (no subcommand): a holder or a processing of a session still running keeps on (a capture
# ends by itself, as at a stop, once its daemon is gone).
$exe = Join-Path $bin 'mindoo.exe'
Get-CimInstance Win32_Process -Filter "Name = 'mindoo.exe'" | Where-Object {
    $_.ExecutablePath -eq $exe -and $_.CommandLine -notmatch '\s(capture|hold|process|ai2|recodoo|gh)(\s|$)'
} | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }

# The files Mindoo runs with.
New-Item -ItemType Directory -Force $Dest, $bin, (Join-Path $Dest 'state'), (Join-Path $Dest 'out') | Out-Null
foreach ($f in 'ai1-settings.json', 'README.md', 'SETTINGS.md') { Copy-Item (Join-Path $src $f) (Join-Path $Dest $f) -Force }
Remove-Item (Join-Path $Dest 'config.ini') -Force -ErrorAction Ignore # until 2026-12-26; the settings come with mindoo.exe now
$own = if ($env:MINDOO_SETTINGS) { $env:MINDOO_SETTINGS } else { Join-Path $env:APPDATA 'Mindoo\settings.json' }
$before = Join-Path (Split-Path $own) 'user.ini'
if (-not (Test-Path -LiteralPath $own) -and (Test-Path -LiteralPath $before)) { & (Join-Path $src 'user-ini-to-settings.ps1') $before $own }
# The chats' --settings: CLAUDE_CODE_PLUGIN_DIRS = the installed mod\.
$settings = Get-Content (Join-Path $src 'settings.json') -Raw | ConvertFrom-Json
$settings.env.CLAUDE_CODE_PLUGIN_DIRS = Join-Path $Dest 'mod'
$settings | ConvertTo-Json -Depth 20 | Set-Content (Join-Path $Dest 'settings.json') -Encoding utf8NoBOM
foreach ($d in 'prompts', 'scripts', 'mod', 'python', 'skills') {
    robocopy (Join-Path $src $d) (Join-Path $Dest $d) /MIR /XD __pycache__ /XF *.pyc /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "copying $d failed (robocopy $LASTEXITCODE)" }
}
$global:LASTEXITCODE = 0
# The skills, for the chats of both accounts: a link in each one's skills folder (one that is there already stays as it is).
if (-not $Beside) {
    foreach ($account in 'c', 'b') {
        $theirs = Join-Path $HOME ".claude-$account"
        if (-not (Test-Path -LiteralPath $theirs)) { continue }
        New-Item -ItemType Directory -Force (Join-Path $theirs 'skills') | Out-Null
        foreach ($skill in Get-ChildItem (Join-Path $Dest 'skills') -Directory) {
            $link = Join-Path $theirs "skills\$($skill.Name)"
            if (-not (Test-Path -LiteralPath $link)) { New-Item -ItemType Junction -Path $link -Target $skill.FullName | Out-Null }
        }
    }
}

# A capture / processing still running from the old exe locks it, but a running exe can be renamed: moved aside.
Get-ChildItem $bin -Filter 'mindoo.old-*.exe' -ErrorAction SilentlyContinue | ForEach-Object { try { Remove-Item $_.FullName -Force -ErrorAction Stop } catch {} }
if (Test-Path $exe) {
    try { Remove-Item $exe -Force -ErrorAction Stop }
    catch { Move-Item $exe (Join-Path $bin "mindoo.old-$(Get-Date -Format yyyyMMddHHmmss).exe") -Force }
}
Copy-Item $built $exe -Force
Write-Host "installed $Dest (bin\mindoo.exe)"
if (-not $NoStart -and -not $Beside) {
    $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$exe`""; CurrentDirectory = $Dest }
    Write-Host "started (pid $($r.ProcessId)); AutoHotkey's next key (or its hello after a reload) finds it"
}
