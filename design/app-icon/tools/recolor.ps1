param([string]$In, [string]$Out, [double]$Base, [double]$Glow, [double]$Chroma = 1.0)
# Works in OKLCH so perceived lightness is kept. Purple tones (hue 250-310) move to $Base, pink glow tones to $Glow.
function Get-Lin([double]$c){ if($c -le 0.04045){ return $c/12.92 } else { return [Math]::Pow(($c+0.055)/1.055,2.4) } }
function Get-Gam([double]$c){ if($c -le 0.0031308){ return 12.92*$c } else { return 1.055*[Math]::Pow($c,1/2.4)-0.055 } }
function ConvertTo-Oklch([string]$hex){
  $cr=Get-Lin ([Convert]::ToInt32($hex.Substring(0,2),16)/255); $cg=Get-Lin ([Convert]::ToInt32($hex.Substring(2,2),16)/255); $cb=Get-Lin ([Convert]::ToInt32($hex.Substring(4,2),16)/255)
  $q1=[Math]::Pow(0.4122214708*$cr+0.5363325363*$cg+0.0514459929*$cb,1/3); $q2=[Math]::Pow(0.2119034982*$cr+0.6806995451*$cg+0.1073969566*$cb,1/3); $q3=[Math]::Pow(0.0883024619*$cr+0.2817188376*$cg+0.6299787005*$cb,1/3)
  $okL=0.2104542553*$q1+0.7936177850*$q2-0.0040720468*$q3; $okA=1.9779984951*$q1-2.4285922050*$q2+0.4505937099*$q3; $okB=0.0259040371*$q1+0.7827717662*$q2-0.8086757660*$q3
  $okC=[Math]::Sqrt($okA*$okA+$okB*$okB); $okH=(([Math]::Atan2($okB,$okA)*180/[Math]::PI)+360)%360
  return @($okL, $okC, $okH) }
function ConvertFrom-Oklch([double]$okL,[double]$okC,[double]$okH){
  $okA=$okC*[Math]::Cos($okH*[Math]::PI/180); $okB=$okC*[Math]::Sin($okH*[Math]::PI/180)
  $q1=[Math]::Pow($okL+0.3963377774*$okA+0.2158037573*$okB,3); $q2=[Math]::Pow($okL-0.1055613458*$okA-0.0638541728*$okB,3); $q3=[Math]::Pow($okL-0.0894841775*$okA-1.2914855480*$okB,3)
  return @((4.0767416621*$q1-3.3077115913*$q2+0.2309699292*$q3), (-1.2684380046*$q1+2.6097574011*$q2-0.3413193965*$q3), (-0.0041960863*$q1-0.7034186147*$q2+1.7076147010*$q3)) }
$text = Get-Content $In -Raw
$text = [regex]::Replace($text, '#([0-9A-Fa-f]{6})', { param($mm)
  $v = ConvertTo-Oklch $mm.Groups[1].Value; $okL=$v[0]; $okC=$v[1]; $okH=$v[2]
  if($okC -lt 0.02){ return $mm.Value }
  if($okH -ge 250 -and $okH -lt 310){ $nh=($Base+($okH-288)+360)%360 } else { $hh= if($okH -lt 90){$okH+360}else{$okH}; $nh=($Glow+($hh-335)*0.5+360)%360 }
  $c=$okC*$Chroma
  for($i=0;$i -lt 80;$i++){ $rgb=ConvertFrom-Oklch $okL $c $nh; if(@($rgb | ? { $_ -lt -0.0005 -or $_ -gt 1.0005 }).Count -eq 0){ break }; $c*=0.95 }
  $hexOut = ($rgb | % { $g8 = Get-Gam ([Math]::Max(0.0, [double]$_)); $v8 = [Math]::Min(1.0, [Math]::Max(0.0, $g8)); '{0:X2}' -f [int][Math]::Round($v8 * 255.0) }) -join ''
  '#' + $hexOut })
Set-Content $Out $text -NoNewline
