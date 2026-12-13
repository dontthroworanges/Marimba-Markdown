param([string]$Svg, [string]$SizeList, [string]$OutDir, [string]$Prefix)
# Renders $Svg at each size with Edge headless on a transparent sheet, then crops each to PNG.
Add-Type -AssemblyName System.Drawing
$Sizes = $SizeList -split "," | % { [int]$_ }
$edge = "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
$uri = ([Uri](Resolve-Path $Svg).Path).AbsoluteUri
$x = 10; $parts = @(); $pos = @{}
foreach ($n in $Sizes) { $parts += "<img src='$uri' style='position:absolute;left:${x}px;top:10px;width:${n}px;height:${n}px'>"; $pos[$n] = $x; $x += $n + 10 }
$w = [Math]::Max($x, 600)
$html = "<!DOCTYPE html><html><body style='margin:0;background:transparent'>" + ($parts -join '') + "</body></html>"
$htmlPath = Join-Path $OutDir "sheet.html"; Set-Content $htmlPath $html -Encoding UTF8
$shot = Join-Path $OutDir "sheet.png"; Remove-Item $shot -ErrorAction SilentlyContinue
$prof = Join-Path $OutDir "edgeprof"
& $edge --headless --disable-gpu --hide-scrollbars --force-device-scale-factor=1 --default-background-color=00000000 --user-data-dir="$prof" --window-size="$w,300" --screenshot="$shot" ([Uri]$htmlPath).AbsoluteUri 2>$null | Out-Null
for ($i=0; $i -lt 50 -and -not (Test-Path $shot); $i++) { Start-Sleep -Milliseconds 200 }
Start-Sleep -Milliseconds 300
$sheet = [System.Drawing.Bitmap]::new($shot)
foreach ($n in $Sizes) {
  $crop = $sheet.Clone([System.Drawing.Rectangle]::new($pos[$n], 10, $n, $n), [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $crop.Save((Join-Path $OutDir "$Prefix-$n.png"), [System.Drawing.Imaging.ImageFormat]::Png); $crop.Dispose()
}
$sheet.Dispose()
