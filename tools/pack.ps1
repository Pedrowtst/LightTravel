# LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
<#
Builds and packs what people download: two programs, and nothing that has to be fetched later.

    powershell -ExecutionPolicy Bypass -File tools\pack.ps1 [-Programs FOLDER]

writes dist\LightTravel-Windows.zip and dist\latest.json. An installed LightTravel reads the second one from the newest release
to see whether it is up to date.
#>
param([string] $Programs)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$page = 'https://github.com/Pedrowtst/LightTravel'
$target = 'x86_64-pc-windows-msvc'
$root = Split-Path $PSScriptRoot
Set-Location $root

if (-not $Programs) {
    # What Microsoft's compiler needs is put into the programs, so nothing has to be installed before them.
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    cargo build --release --locked --target $target -p lighttravel -p lighttravel-connector --bins
    if ($LASTEXITCODE) { throw 'The programs could not be built.' }
    $built = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $Programs = Join-Path $built "$target\release"
}
$version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "([\d.]+)"').Groups[1].Value
if (-not $version) { throw 'Cargo.toml names no version.' }

$parts = [ordered]@{}
foreach ($name in 'Install LightTravel.cmd', 'LICENSE', 'NOTICE', 'README.md', 'THIRD-PARTY.md', 'assets/lighttravel.ico') {
    $parts[$name] = [IO.File]::ReadAllBytes("$root\$name")
}
foreach ($name in 'lighttravel-mcp.exe', 'lighttravel.exe') { $parts[$name] = [IO.File]::ReadAllBytes((Join-Path $Programs $name)) }
$parts['version.txt'] = [Text.Encoding]::ASCII.GetBytes($version)

$null = New-Item -ItemType Directory -Force "$root\dist"
$package = "$root\dist\LightTravel-Windows.zip"
$made = [DateTimeOffset]::FromUnixTimeSeconds([long](git log -1 --format=%ct)) # so the same files make the same download
$file = [IO.File]::Create($package)
$zip = New-Object IO.Compression.ZipArchive $file, ([IO.Compression.ZipArchiveMode]::Create)
foreach ($name in $parts.Keys) {
    $entry = $zip.CreateEntry("LightTravel/$name", [IO.Compression.CompressionLevel]::Optimal)
    $entry.LastWriteTime = $made
    $into = $entry.Open()
    $into.Write($parts[$name], 0, $parts[$name].Length)
    $into.Dispose()
}
$zip.Dispose()
$file.Dispose()

$latest = [ordered]@{
    version = $version
    url     = "$page/releases/download/v$version/LightTravel-Windows.zip"
    sha256  = (Get-FileHash $package -Algorithm SHA256).Hash.ToLower()
    page    = "$page/releases/tag/v$version"
}
[IO.File]::WriteAllText("$root\dist\latest.json", (ConvertTo-Json $latest) + "`n")
$whole = ($parts.Values | Measure-Object -Property Length -Sum).Sum
'LightTravel-Windows.zip: LightTravel {0}, {1} files, {2:N1} MB, unpacked {3:N1} MB' -f $version, $parts.Count, ((Get-Item $package).Length / 1e6), ($whole / 1e6)
