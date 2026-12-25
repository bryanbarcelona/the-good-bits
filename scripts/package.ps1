<#
.SYNOPSIS
Builds the Windows installer, with FFmpeg included.

.PARAMETER FfmpegDir
Folder of an FFmpeg build: it holds bin\ffmpeg.exe, bin\ffprobe.exe and LICENSE.
#>
param([Parameter(Mandatory)][string]$FfmpegDir)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$staging = Join-Path $root '.tools\ffmpeg'
New-Item -ItemType Directory -Force $staging | Out-Null
Copy-Item (Join-Path $FfmpegDir 'bin\ffmpeg.exe'), (Join-Path $FfmpegDir 'bin\ffprobe.exe') $staging
# FFmpeg is distributed under its own licence, which has to travel with it.
Copy-Item (Join-Path $FfmpegDir 'LICENSE') (Join-Path $staging 'LICENSE-FFmpeg.txt')
Copy-Item (Join-Path $FfmpegDir 'README.txt') (Join-Path $staging 'README-FFmpeg.txt')

# The git tag is the version; before the first release it is 0.0.0.
$tag = git -C $root tag --list 'v*' --sort=-v:refname | Select-Object -First 1
$version = if ($tag) { $tag.TrimStart('v') } else { '0.0.0' }

$files = 'ffmpeg.exe', 'ffprobe.exe', 'LICENSE-FFmpeg.txt', 'README-FFmpeg.txt'
$resources = @{}
foreach ($file in $files) { $resources["../../.tools/ffmpeg/$file"] = "ffmpeg/$file" }
$config = Join-Path $root '.tools\bundle.json'
# Windows PowerShell writes a byte order mark with -Encoding utf8, which Tauri rejects.
[IO.File]::WriteAllText($config, (@{ version = $version; bundle = @{ resources = $resources } } | ConvertTo-Json -Depth 4))

Push-Location (Join-Path $root 'app\src-tauri')
try {
    npx --yes '@tauri-apps/cli@2' build --config $config
    if ($LASTEXITCODE -ne 0) { throw "the build failed with code $LASTEXITCODE" }
} finally {
    Pop-Location
}
Get-ChildItem (Join-Path $root 'target\release\bundle\nsis') -Filter '*.exe' | Select-Object FullName, Length
