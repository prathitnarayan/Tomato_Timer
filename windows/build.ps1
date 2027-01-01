# Builds build\TomatoTimerSetup.exe on a Windows PC.
# Needs Rust (https://rustup.rs) and NSIS (winget install NSIS.NSIS).
#   powershell -ExecutionPolicy Bypass -File windows\build.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$version = if ($env:VERSION) { $env:VERSION } else { (Get-Content ..\VERSION -Raw).Trim() }
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "The version must look like 1.2.3, not '$version'" }
# Only the first "version" line is the app's own. The later one belongs to a library.
([regex]'(?m)^version = "[^"]+"').Replace((Get-Content Cargo.toml -Raw), "version = `"$version`"", 1) | Set-Content Cargo.toml -NoNewline

$env:RUSTFLAGS = '-C target-feature=+crt-static' # one exe, nothing else to install
cargo test
if ($LASTEXITCODE) { throw 'Tests failed' }
cargo build --release
if ($LASTEXITCODE) { throw 'Build failed' }

$nsis = Get-Command makensis -ErrorAction SilentlyContinue
$nsis = if ($nsis) { $nsis.Source } else { "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
New-Item -ItemType Directory -Force ..\build | Out-Null
$out = (Resolve-Path ..\build).Path
& $nsis /V2 "/DVERSION=$version" "/DEXE=$PSScriptRoot\target\release\TomatoTimer.exe" "/DOUT=$out\TomatoTimerSetup.exe" installer.nsi
if ($LASTEXITCODE) { throw 'Installer failed' }
Write-Host "Made $out\TomatoTimerSetup.exe"
