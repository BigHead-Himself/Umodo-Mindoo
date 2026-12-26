# Builds Mindoo (release) and installs it in %LOCALAPPDATA%\Umodo\Mindoo (or -Dest / MINDOO_ROOT): bin\mindoo.exe and
# the files it runs with (config.ini, settings.json, ai1-settings.json, README.md, prompts\, scripts\, mod\, python\).
# What Mindoo keeps there itself (state\, out\, state-test\, out-test\, .old\) is left alone. Then it (re)starts the
# daemon so it outlives this shell.
#   pwsh -File install.ps1 [-NoBuild] [-NoStart] [-Dest <folder>]
# The code is in the Umodo-Mindoo repository since 2026-12-03 (checked out in C:\WORKSPACE\UMOD\apps\mindoo);
# until then Mindoo ran from its own folder,
# C:\Users\Anon\speech2text-claude (rust\install.ps1 installed bin\mindoo.exe there).
# The running daemon (whichever folder it runs from: they all own the window class S2T_Daemon) is asked to quit first
# (command 9); its ready chats stay and the new daemon takes them over when they share its state\ folder.
param([switch]$NoBuild, [switch]$NoStart, [string]$Dest)
$ErrorActionPreference = 'Stop'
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
if ($h -ne [IntPtr]::Zero) {
    [void][M.U]::PostMessageW($h, 0x8531, [IntPtr]9, [IntPtr]::Zero)
    for ($i = 0; $i -lt 50 -and [M.U]::FindWindowW('S2T_Daemon', [IntPtr]::Zero) -ne [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100 }
}
# Only a daemon left over (no subcommand): a holder or a processing of a session still running keeps on (a capture
# ends by itself, as at a stop, once its daemon is gone).
$exe = Join-Path $bin 'mindoo.exe'
Get-CimInstance Win32_Process -Filter "Name = 'mindoo.exe'" | Where-Object {
    $_.ExecutablePath -eq $exe -and $_.CommandLine -notmatch '\s(capture|hold|process|ai2|gh)\s'
} | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }

# The files Mindoo runs with.
New-Item -ItemType Directory -Force $Dest, $bin, (Join-Path $Dest 'state'), (Join-Path $Dest 'out') | Out-Null
foreach ($f in 'config.ini', 'ai1-settings.json', 'README.md') { Copy-Item (Join-Path $src $f) (Join-Path $Dest $f) -Force }
# The chats' --settings: CLAUDE_CODE_PLUGIN_DIRS = the installed mod\.
$settings = Get-Content (Join-Path $src 'settings.json') -Raw | ConvertFrom-Json
$settings.env.CLAUDE_CODE_PLUGIN_DIRS = Join-Path $Dest 'mod'
$settings | ConvertTo-Json -Depth 20 | Set-Content (Join-Path $Dest 'settings.json') -Encoding utf8NoBOM
foreach ($d in 'prompts', 'scripts', 'mod', 'python') {
    robocopy (Join-Path $src $d) (Join-Path $Dest $d) /MIR /XD __pycache__ /XF *.pyc /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "copying $d failed (robocopy $LASTEXITCODE)" }
}
$global:LASTEXITCODE = 0

# A capture / processing still running from the old exe locks it, but a running exe can be renamed: moved aside.
Get-ChildItem $bin -Filter 'mindoo.old-*.exe' -ErrorAction SilentlyContinue | ForEach-Object { try { Remove-Item $_.FullName -Force -ErrorAction Stop } catch {} }
if (Test-Path $exe) {
    try { Remove-Item $exe -Force -ErrorAction Stop }
    catch { Move-Item $exe (Join-Path $bin "mindoo.old-$(Get-Date -Format yyyyMMddHHmmss).exe") -Force }
}
Copy-Item $built $exe -Force
Write-Host "installed $Dest (bin\mindoo.exe)"
if (-not $NoStart) {
    $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$exe`""; CurrentDirectory = $Dest }
    Write-Host "started (pid $($r.ProcessId)); AutoHotkey's next key (or its hello after a reload) finds it"
}
