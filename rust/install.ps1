# Builds Mindoo (release), installs it as ..\bin\mindoo.exe and (re)starts it so it outlives this shell.
#   pwsh -File install.ps1 [-NoBuild] [-NoStart]
# The running daemon (Rust or the old Python one: both own the window class S2T_Daemon) is asked to quit first
# (command 9); its ready chats stay and the new daemon takes them over (same state\ files).
param([switch]$NoBuild, [switch]$NoStart)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$root = Split-Path $here
$bin = Join-Path $root 'bin'
if (-not $NoBuild) {
    $env:PATH = "$HOME\.cargo\bin;$env:PATH"
    Push-Location $here
    try { cargo build --release; if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" } } finally { Pop-Location }
}
Add-Type -Namespace M -Name U -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, IntPtr t);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
'@
$h = [M.U]::FindWindowW('S2T_Daemon', [IntPtr]::Zero)
if ($h -ne [IntPtr]::Zero) {
    [void][M.U]::PostMessageW($h, 0x8531, [IntPtr]9, [IntPtr]::Zero)
    for ($i = 0; $i -lt 50 -and [M.U]::FindWindowW('S2T_Daemon', [IntPtr]::Zero) -ne [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100 }
}
# Only a daemon left over (no subcommand): a capture, a holder or a processing of a session still running keep on.
$exe = Join-Path $bin 'mindoo.exe'
Get-CimInstance Win32_Process -Filter "Name = 'mindoo.exe'" | Where-Object {
    $_.ExecutablePath -eq $exe -and $_.CommandLine -notmatch '\s(capture|hold|process|ai2)\s'
} | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
New-Item -ItemType Directory -Force $bin | Out-Null
# A capture / processing still running from the old exe locks it, but a running exe can be renamed: moved aside.
Get-ChildItem $bin -Filter 'mindoo.old-*.exe' -ErrorAction SilentlyContinue | ForEach-Object { try { Remove-Item $_.FullName -Force -ErrorAction Stop } catch {} }
if (Test-Path $exe) {
    try { Remove-Item $exe -Force -ErrorAction Stop }
    catch { Move-Item $exe (Join-Path $bin "mindoo.old-$(Get-Date -Format yyyyMMddHHmmss).exe") -Force }
}
Copy-Item (Join-Path $here 'target\release\mindoo.exe') $exe -Force
Write-Host "installed $(Join-Path $bin 'mindoo.exe')"
if (-not $NoStart) {
    $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$(Join-Path $bin 'mindoo.exe')`""; CurrentDirectory = $root }
    Write-Host "started (pid $($r.ProcessId)); AutoHotkey's next key (or its hello after a reload) finds it"
}
