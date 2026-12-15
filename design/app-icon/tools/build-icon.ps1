# Rebuilds every app icon file in assets/ in one colour.
#   pwsh design/app-icon/tools/build-icon.ps1 -Base 35 -Glow 70      # orange-red (current)
# -Base and -Glow are OKLCH hues: see design/app-icon/README.md for the colours tried so far.
# Needs Microsoft Edge (used headless to render the SVGs).
param([double]$Base = 35, [double]$Glow = 70, [double]$Chroma = 1.0)
$ErrorActionPreference = 'Stop'
$tools  = $PSScriptRoot
$design = Split-Path $tools
$repo   = Split-Path (Split-Path $design)
$assets = Join-Path $repo 'assets'
$work   = Join-Path ([IO.Path]::GetTempPath()) "app-icon-build-$PID"
New-Item -ItemType Directory -Force $work | Out-Null
try {
  # 1. Recolour the purple sources into the three SVGs the app uses.
  $svgs = @{ 'main' = 'marimba-markdown.svg'; '32' = 'marimba-markdown-32.svg'; '16' = 'marimba-markdown-16.svg' }
  $src  = @{ 'main' = 'purple-256.svg';      '32' = 'purple-32.svg';          '16' = 'purple-16.svg' }
  foreach ($k in $svgs.Keys) {
    & (Join-Path $tools 'recolor.ps1') -In (Join-Path $design "sources\$($src[$k])") -Out (Join-Path $assets $svgs[$k]) -Base $Base -Glow $Glow -Chroma $Chroma
  }
  # 2. Render each SVG at every size the PNGs and .ico need.
  $sizes = '16,20,24,30,32,36,40,48,60,64,72,80,96,128,192,256'
  foreach ($k in $svgs.Keys) {
    & (Join-Path $tools 'render.ps1') -Svg (Join-Path $assets $svgs[$k]) -SizeList $sizes -OutDir $work -Prefix $k
  }
  # 3. Title bar (48px from the 16px design), About (192px) and 256px PNGs, then the .ico.
  Copy-Item (Join-Path $work '16-48.png')    (Join-Path $assets 'marimba-markdown-titlebar.png') -Force
  Copy-Item (Join-Path $work 'main-192.png') (Join-Path $assets 'marimba-markdown-about.png') -Force
  Copy-Item (Join-Path $work 'main-256.png') (Join-Path $assets 'marimba-markdown-256.png') -Force
  & (Join-Path $tools 'ico.ps1') -Dir $work -Out (Join-Path $assets 'marimba-markdown.ico')
  Write-Host "Icon files rebuilt in $assets. Run cargo build to embed the new .ico."
} finally { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }
