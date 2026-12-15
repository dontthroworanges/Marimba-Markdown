# Builds the Markdown file icon (the icon Explorer shows for .md and .markdown files once the app
# opens them) from the app icon, laid out as Word's document icon is: a page with a grey border
# and a wide curve at its top right corner, the app's sections on the page where Word has its
# picture, and the app's M badge at the bottom left, with a gap cut round it in the sections.
#   pwsh design/app-icon/tools/build-file-icon.ps1
# Run it after build-icon.ps1, so the file icon takes the app icon's colours. Writes
# assets/markdown-file.svg, -32.svg and -16.svg, then assets/markdown-file.ico. Needs Microsoft Edge.
$ErrorActionPreference = 'Stop'
$tools  = $PSScriptRoot
$repo   = Split-Path (Split-Path (Split-Path $tools))
$assets = Join-Path $repo 'assets'

# Per detail level, all on the 256-unit grid of the SVGs, measured from Word's icon at the size
# the level is drawn at (256px; 32px, where a pixel is 8 units; 16px, where it is 16):
#   Page    the page's outline;
#   Border  the width of its grey border, inside the outline;
#   Art     where the app's sections go (they are 192 by 240 at 32,8 in the app icon);
#   Badge   the badge's left, top and size (the app icon has it at 0 and its own top and size);
#   Gap     the gap cut round the badge in the sections.
$levels = [ordered]@{
  'main' = @{
    App = 'marimba-markdown.svg'; Out = 'markdown-file.svg'
    Page = 'M62 16H172C194 16 215 37 215 59V216C215 229 208 238 194 238H62C48 238 41 229 41 216V38C41 25 48 16 62 16Z'
    Border = 5; Art = 'translate(64 64) scale(.5)'; Badge = @(10, 142, 104); Gap = 8
  }
  '32' = @{
    App = 'marimba-markdown-32.svg'; Out = 'markdown-file-32.svg'
    Page = 'M44 8H180C204 8 224 28 224 52V236C224 243 219 248 212 248H44C37 248 32 243 32 236V20C32 13 37 8 44 8Z'
    Border = 8; Art = 'translate(64 60) scale(.5)'; Badge = @(0, 152, 104); Gap = 8
  }
  '16' = @{
    App = 'marimba-markdown-16.svg'; Out = 'markdown-file-16.svg'
    Page = 'M40 0H192C210 0 224 14 224 32V248C224 252 220 256 216 256H40C36 256 32 252 32 248V8C32 4 36 0 40 0Z'
    Border = 16; Art = 'translate(64 60) scale(.5)'; Badge = @(0, 144, 112); Gap = 16
  }
}

function Get-Match([string]$text, [string]$pattern) {
  $m = [regex]::Match($text, $pattern, 'Singleline')
  if (-not $m.Success) { throw "Not found in the app icon: $pattern" }
  $m.Groups[1].Value
}

foreach ($k in $levels.Keys) {
  $level = $levels[$k]
  $app = Get-Content -Raw (Join-Path $assets $level.App)
  $defs  = Get-Match $app '<defs>(.*?)</defs>'
  $body  = Get-Match $app '<g clip-path="url\(#body\)">(.*?)</g>'
  $badge = Get-Match $app '(<g clip-path="url\(#badge\)">.*?</g>)'
  $m     = Get-Match $app '(<path d="M[^"]*" fill="#fff"/>)\s*</svg>'
  # Where the badge is in the app icon: a square at the left edge.
  $top  = [double](Get-Match $app '<clipPath id="badge"><rect y="([\d.]+)"')
  $size = [double](Get-Match $app '<clipPath id="badge"><rect y="[\d.]+" width="([\d.]+)"')
  $rx   = [double](Get-Match $app '<clipPath id="badge"><rect [^>]*rx="([\d.]+)"')
  # The badge's shadow on the sections is the last thing in them; Word's badge has none.
  $shadow = Get-Match $body '(<rect [^>]*filter="url\(#sh\)"/>)\s*$'
  $sections = $body.Replace($shadow, '')

  # The badge, moved and scaled from where the app icon has it to where Word has its own.
  ($bx, $by, $bs) = $level.Badge
  $scale = $bs / $size
  $place = "translate($bx $by) scale($scale) translate(0 -$top)"
  # The gap round it, as a mask on the sections: the badge's square, larger by the gap.
  $g = $level.Gap
  $cutRx = $rx * $scale + $g
  $cut = "<rect x=`"$($bx - $g)`" y=`"$($by - $g)`" width=`"$($bs + 2 * $g)`" height=`"$($bs + 2 * $g)`" rx=`"$cutRx`" fill=`"#000`"/>"

  $px = if ($k -eq 'main') { 256 } else { [int]$k }
  $svg = @"
<svg xmlns="http://www.w3.org/2000/svg" width="$px" height="$px" viewBox="0 0 256 256" fill="none">
  <defs>$defs
    <linearGradient id="paper" x1="41" y1="16" x2="215" y2="238" gradientUnits="userSpaceOnUse"><stop stop-color="#FCFCFC"/><stop offset="1" stop-color="#EFEFEF"/></linearGradient>
    <linearGradient id="edge" x1="0" y1="0" x2="0" y2="256" gradientUnits="userSpaceOnUse"><stop stop-color="#BBBBBB"/><stop offset=".5" stop-color="#A4A4A4"/><stop offset="1" stop-color="#868686"/></linearGradient>
    <clipPath id="page"><path d="$($level.Page)"/></clipPath>
    <mask id="gap" maskUnits="userSpaceOnUse" x="0" y="0" width="256" height="256"><rect width="256" height="256" fill="#fff"/>$cut</mask>
  </defs>
  <path d="$($level.Page)" fill="url(#paper)"/>
  <path d="$($level.Page)" stroke="url(#edge)" stroke-width="$(2 * $level.Border)" clip-path="url(#page)"/>
  <g mask="url(#gap)"><g transform="$($level.Art)"><g clip-path="url(#body)">$sections</g></g></g>
  <g transform="$place">
  $badge
  $m
  </g>
</svg>
"@
  Set-Content -Encoding utf8NoBOM (Join-Path $assets $level.Out) $svg
}

$work = Join-Path ([IO.Path]::GetTempPath()) "file-icon-build-$PID"
New-Item -ItemType Directory -Force $work | Out-Null
try {
  $sizes = '16,20,24,30,32,36,40,48,60,64,72,80,96,128,256'
  foreach ($k in $levels.Keys) {
    & (Join-Path $tools 'render.ps1') -Svg (Join-Path $assets $levels[$k].Out) -SizeList $sizes -OutDir $work -Prefix $k
  }
  & (Join-Path $tools 'ico.ps1') -Dir $work -Out (Join-Path $assets 'markdown-file.ico')
  Copy-Item (Join-Path $work 'main-256.png') (Join-Path $assets 'markdown-file-256.png') -Force
  Write-Host "File icon rebuilt in $assets. Run cargo build to embed it."
} finally { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }
