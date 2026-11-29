#Requires -Version 5.1
<#
.SYNOPSIS
    Install TetherCraft from a GitHub release. No checkout, no toolchain.

.DESCRIPTION
    Owned by this repo (not vendored): the no-checkout installer behind
    "tell Claude: install tethercraft from github sandraschi".
    Needs only winget-provided gh (GitHub.cli). Downloads the release exes,
    verifies SHA256, installs per-user (no elevation), adds PATH and a
    Start Menu shortcut, then prints the host quickstart.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File install-from-release.ps1
    powershell -NoProfile -ExecutionPolicy Bypass -File install-from-release.ps1 -Version v0.10.0
#>
param(
    [string]$Version = "",
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\TetherCraft')
)

$ErrorActionPreference = 'Stop'

function Fail([string]$m) { Write-Host "[tethercraft] ERROR: $m" -ForegroundColor Red; exit 1 }

if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    Fail "gh not found. Run: winget install GitHub.cli --source winget --silent, then retry"
}
if (-not $Version) {
    $Version = (& gh release view --repo sandraschi/tethercraft --json tagName -q .tagName 2>$null)
    if (-not $Version) { Fail "cannot list releases. Check network, then pass -Version vX.Y.Z by hand" }
}
Write-Host "[tethercraft] release $Version" -ForegroundColor Cyan

$stage = Join-Path ([IO.Path]::GetTempPath()) "tethercraft-install-$PID"
New-Item -ItemType Directory -Force -Path $stage | Out-Null
& gh release download $Version --repo sandraschi/tethercraft --pattern "tethercraft*.exe" --pattern "SHA256SUMS.txt" --dir $stage --clobber
if ($LASTEXITCODE -ne 0) { Fail "download failed (exit $LASTEXITCODE)" }

$exe = Join-Path $stage 'tethercraft.exe'
$mcp = Join-Path $stage 'tethercraft-mcp.exe'
$ok = $true
foreach ($f in @($exe, $mcp)) { if (-not (Test-Path -LiteralPath $f)) { $ok = $false } }
if (-not $ok) { Fail "release $Version has no tethercraft exes" }

$sums = Join-Path $stage 'SHA256SUMS.txt'
if (Test-Path -LiteralPath $sums) {
    $hashes = @{}
    foreach ($line in (Get-Content -LiteralPath $sums)) {
        $parts = $line -split '\s+', 2
        if ($parts.Count -eq 2) { $hashes[$parts[1].Trim('* ')] = $parts[0] }
    }
    foreach ($f in @($exe, $mcp)) {
        $name = Split-Path -Leaf $f
        $want = $hashes[$name]
        if (-not $want) { Fail "SHA256SUMS.txt has no entry for $name" }
        $got = (Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash.ToLower()
        if ($got -ne $want.ToLower()) { Fail "SHA256 mismatch for $name" }
        Write-Host "[tethercraft] sha256 ok: $name" -ForegroundColor Green
    }
} else {
    Write-Host '[tethercraft] no SHA256SUMS.txt in release; skipping verification' -ForegroundColor Yellow
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $InstallDir 'tethercraft.exe') -Force
Copy-Item -LiteralPath $mcp -Destination (Join-Path $InstallDir 'tethercraft-mcp.exe') -Force

$current = [Environment]::GetEnvironmentVariable('Path', 'User')
if (-not $current) { $current = '' }
if (($current -split ';') -notcontains $InstallDir) {
    [Environment]::SetEnvironmentVariable('Path', ($current + ';' + $InstallDir), 'User')
    $env:Path = $InstallDir + ';' + $env:Path
}

$shell = New-Object -ComObject WScript.Shell
$menuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\TetherCraft'
New-Item -ItemType Directory -Force -Path $menuDir | Out-Null
$link = $shell.CreateShortcut((Join-Path $menuDir 'TetherCraft.lnk'))
$link.TargetPath = Join-Path $InstallDir 'tethercraft.exe'
$link.WorkingDirectory = $InstallDir
$link.Save()

Remove-Item -LiteralPath $stage -Recurse -Force
Write-Host "[tethercraft] installed $Version to $InstallDir (PATH + Start Menu)" -ForegroundColor Green

# Nudge Explorer so new terminals see the PATH without a logoff.
Add-Type -Namespace TetherCraftInstall -Name Native -MemberDefinition @'
[DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Auto)]
public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
'@ | Out-Null
$HWND_BROADCAST = [IntPtr]0xffff
$WM_SETTINGCHANGE = 0x1A
$SMTO_ABORTIFHUNG = 0x0002
$ret = [UIntPtr]::Zero
[TetherCraftInstall.Native]::SendMessageTimeout($HWND_BROADCAST, $WM_SETTINGCHANGE, [UIntPtr]::Zero, 'Environment', $SMTO_ABORTIFHUNG, 5000, [ref]$ret) | Out-Null
Write-Host ''
Write-Host 'Next: make a password file, then host this PC or connect out.'
Write-Host '  Host:    tethercraft host --port 21120 --password-file .\pw.txt --grants keyboard,clipboard,file'
Write-Host '  Connect: tethercraft book add <name> <host-id> --addr <HOST-IP>:21120'
Write-Host '  Guide:   https://github.com/sandraschi/tethercraft/blob/main/docs/CONFIGURATION.md'
