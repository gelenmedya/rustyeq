# Builds the release and packs it with Velopack: Releases\rustyeq-win-Setup.exe and the update packages.
#   powershell -ExecutionPolicy Bypass -File scripts\pack.ps1            (version from Cargo.toml)
#   powershell -ExecutionPolicy Bypass -File scripts\pack.ps1 -Version 0.2.0
# Needs vpk (dotnet tool install -g vpk --version 1.2.161). Uploading is a separate step, see the README.
param([string]$Version)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
if (-not $Version) { $Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value }
cargo build --release -p eq-app
if ($LASTEXITCODE -ne 0) { exit 1 }
# the engine DLL (docs/ENGINE.md) in its own profile: inside audiodg a panic must unwind into a pass-through, not abort
cargo build --profile engine -p eq-apo
if ($LASTEXITCODE -ne 0) { exit 1 }
Remove-Item publish -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory publish | Out-Null
Copy-Item target\release\rustyeq.exe, target\engine\rustyeq_apo.dll, LICENSE publish
# the author's name is spelled out by code points so that this file stays plain ASCII for Windows PowerShell
$author = [char]0xD6 + 'zer G' + [char]0xFC + 'zel'
vpk pack -u rustyeq -v $Version -p publish -e rustyeq.exe --packTitle rustyeq --packAuthors $author -i crates\eq-app\assets\rustyeq.ico
if ($LASTEXITCODE -ne 0) { exit 1 }
"packed rustyeq $Version into Releases\"
