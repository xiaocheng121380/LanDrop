param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$VersionLine = Select-String -Path (Join-Path $Root "Cargo.toml") -Pattern '^version = "([^"]+)"' | Select-Object -First 1
if (-not $VersionLine) { throw "Could not read the package version from Cargo.toml" }
$Version = $VersionLine.Matches[0].Groups[1].Value

if (-not $SkipBuild) {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    cargo build --release --locked --no-default-features --target-dir target\console
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$Exe = Join-Path $Root "target\release\landrop.exe"
if (-not (Test-Path -LiteralPath $Exe)) {
    throw "Release binary not found at $Exe. Run cargo build --release first."
}
$CliExe = Join-Path $Root "target\console\release\landrop.exe"
if (-not (Test-Path -LiteralPath $CliExe)) {
    throw "Headless binary not found at $CliExe. Build it with: cargo build --release --no-default-features --target-dir target\console"
}

$Dist = Join-Path $Root "dist"
$Stage = Join-Path $Dist "LanDrop-$Version-windows-x64"
$Archive = Join-Path $Dist "LanDrop-$Version-windows-x64.zip"
$Standalone = Join-Path $Dist "LanDrop-$Version-windows-x64.exe"

New-Item -ItemType Directory -Force -Path $Dist | Out-Null
if (Test-Path -LiteralPath $Stage) { Remove-Item -LiteralPath $Stage -Recurse -Force }
if (Test-Path -LiteralPath $Archive) { Remove-Item -LiteralPath $Archive -Force }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null

Copy-Item -LiteralPath $Exe -Destination (Join-Path $Stage "LanDrop.exe")
Copy-Item -LiteralPath $CliExe -Destination (Join-Path $Stage "LanDrop-cli.exe")
Copy-Item -LiteralPath (Join-Path $Root "README.md") -Destination $Stage
Copy-Item -LiteralPath (Join-Path $Root "LICENSE") -Destination $Stage
New-Item -ItemType Directory -Force -Path (Join-Path $Stage "docs") | Out-Null
Copy-Item -LiteralPath (Join-Path $Root "docs\screenshots") -Destination (Join-Path $Stage "docs") -Recurse

@"
LanDrop $Version - Windows x64

1. Double-click LanDrop.exe. It shares the directory it is started from and opens the desktop window.
2. Open the displayed http://192.168.x.x:23891 address in a browser on a device on the same LAN.
3. If Windows Firewall asks, allow LanDrop on private networks only.
4. Use the desktop window or the local "管理页面" to add folders and optionally allow uploads.
5. Closing the window stops sharing. Configuration: %APPDATA%\LanDrop\config.json
6. For a console/headless server, run LanDrop-cli.exe --headless --no-open (smaller, no desktop window).

See README.md for the full manual. LanDrop is designed for trusted local networks only.
"@ | Set-Content -LiteralPath (Join-Path $Stage "QUICKSTART.txt") -Encoding utf8

Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Archive -Force
Copy-Item -LiteralPath $Exe -Destination $Standalone -Force

Write-Host ""
Write-Host "Windows packages created:"
Get-Item -LiteralPath $Archive, $Standalone | ForEach-Object {
    Write-Host ("  {0}  {1:N0} bytes" -f $_.FullName, $_.Length)
}
Write-Host ""
Write-Host "SHA256:"
Get-FileHash -Algorithm SHA256 -LiteralPath $Archive, $Standalone | ForEach-Object {
    Write-Host ("  {0}  {1}" -f $_.Hash, (Split-Path -Leaf $_.Path))
}
