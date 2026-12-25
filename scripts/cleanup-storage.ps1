<#
.SYNOPSIS
    Cleans stale Rust build artifacts & temporary local caches in MCBOX without losing
    your Minecraft 26.3 prepared assets (`.local/prepared-26.3`), world saves, or source code.

.DESCRIPTION
    Modes:
      Default (surgical):
        - Removes `target/*/incremental/` (often 10-15 GB of dead Cargo sessions).
        - Deduplicates old hashed `.rlib`/`.rmeta`/`.pdb`/`.exe`/`.d` files in `target/*/deps`
          and old hashed crate dirs in `target/*/build` (keeps newest generation per crate so
          `target/fast/studio-engine.exe` stays ready to play!).
        - Removes old `.local/*_verify*` screenshot folders, caps `.local/acp_snapshots` to 12,
          and prunes stale `.local/studio-worlds/.horizon-cache/mod-content/*` overlays (keeps 1).
      -DropDebug:
        - Also removes `target/debug` completely (keeps `target/fast/studio-engine.exe` intact).
      -Deep:
        - Removes all of `target/` plus regenerable `.local/` caches (still preserves
          `.local/prepared-26.3`, `.local/studio-worlds/saves`, `.local/imported-mods`, and `.local/jdk25`).
#>
param(
    [switch]$DropDebug,
    [switch]$Deep
)

$ErrorActionPreference = "SilentlyContinue"
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

function Get-DirBytes([string]$path) {
    if (-not (Test-Path $path)) { return 0L }
    $sum = (Get-ChildItem $path -Recurse -Force -File | Measure-Object -Property Length -Sum).Sum
    if ($null -eq $sum) { return 0L }
    return [int64]$sum
}

function Remove-StaleHashedFiles([string]$depsDir) {
    if (-not (Test-Path $depsDir)) { return }
    # Group by "<crate_base><ext>" stripping the trailing 16-hex Cargo hash, keep only the newest
    $files = Get-ChildItem $depsDir -File | Where-Object { $_.BaseName -match '-[0-9a-f]{16}$' }
    $groups = $files | Group-Object { ($_.BaseName -replace '-[0-9a-f]{16}$', '') + $_.Extension.ToLowerInvariant() }
    foreach ($g in $groups) {
        if ($g.Count -le 1) { continue }
        $g.Group | Sort-Object LastWriteTime -Descending | Select-Object -Skip 1 | ForEach-Object {
            Remove-Item $_.FullName -Force
        }
    }
}

function Remove-StaleBuildDirs([string]$buildDir) {
    if (-not (Test-Path $buildDir)) { return }
    $dirs = Get-ChildItem $buildDir -Directory | Where-Object { $_.Name -match '-[0-9a-f]{16}$' }
    $groups = $dirs | Group-Object { $_.Name -replace '-[0-9a-f]{16}$', '' }
    foreach ($g in $groups) {
        if ($g.Count -le 2) { continue }
        # Keep the 2 newest (build-script binary dir + build-script out dir)
        $g.Group | Sort-Object LastWriteTime -Descending | Select-Object -Skip 2 | ForEach-Object {
            Remove-Item $_.FullName -Recurse -Force
        }
    }
}

$beforeTarget = Get-DirBytes "target"
$beforeLocal  = Get-DirBytes ".local"

Write-Host ("Before cleanup -> target: {0:N2} GB | .local: {1:N2} GB" -f ($beforeTarget / 1GB), ($beforeLocal / 1GB))

if ($Deep) {
    if (Test-Path "target") {
        Write-Host "Removing entire target/ directory..."
        Remove-Item "target" -Recurse -Force
    }
} else {
    if ($DropDebug -and (Test-Path "target\debug")) {
        Write-Host "Removing target/debug/ (keeping target/fast/studio-engine.exe)..."
        Remove-Item "target\debug" -Recurse -Force
    }
    foreach ($prof in @("debug", "fast", "release")) {
        $pDir = Join-Path "target" $prof
        if (-not (Test-Path $pDir)) { continue }
        $inc = Join-Path $pDir "incremental"
        if (Test-Path $inc) {
            Write-Host "Removing $inc..."
            Remove-Item $inc -Recurse -Force
        }
        Write-Host "Deduplicating stale hashed artifacts in $pDir\deps and $pDir\build..."
        Remove-StaleHashedFiles (Join-Path $pDir "deps")
        Remove-StaleBuildDirs   (Join-Path $pDir "build")
    }
}

# Clean historical verification screenshot folders in .local/*_verify*
Get-ChildItem ".local" -Directory -Filter "*verify*" | ForEach-Object {
    Write-Host "Removing old verification folder: $($_.FullName)"
    Remove-Item $_.FullName -Recurse -Force
}

# Cap .local/acp_snapshots at 12 newest captures (or empty on -Deep)
$snapDir = ".local\acp_snapshots"
if (Test-Path $snapDir) {
    $keepSnaps = if ($Deep) { 0 } else { 12 }
    Get-ChildItem $snapDir -File | Sort-Object LastWriteTime -Descending | Select-Object -Skip $keepSnaps | ForEach-Object {
        Remove-Item $_.FullName -Force
    }
}

# Prune duplicate Horizon mod-content overlays (142 MB each) keeping newest 1
$modCache = ".local\studio-worlds\.horizon-cache\mod-content"
if (Test-Path $modCache) {
    Get-ChildItem $modCache -Directory | Sort-Object LastWriteTime -Descending | Select-Object -Skip 1 | ForEach-Object {
        Write-Host "Removing stale Horizon mod-content overlay: $($_.Name)"
        Remove-Item $_.FullName -Recurse -Force
    }
}

$afterTarget = Get-DirBytes "target"
$afterLocal  = Get-DirBytes ".local"
$freedGB = (($beforeTarget + $beforeLocal) - ($afterTarget + $afterLocal)) / 1GB

Write-Host ("After cleanup  -> target: {0:N2} GB | .local: {1:N2} GB" -f ($afterTarget / 1GB), ($afterLocal / 1GB))
Write-Host ("Total freed: {0:N2} GB" -f $freedGB)
