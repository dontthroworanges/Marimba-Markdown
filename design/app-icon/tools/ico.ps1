param([string]$Dir, [string]$Out)
Add-Type -AssemblyName System.Drawing
$map = [ordered]@{16='16';20='16';24='32';30='32';32='32';36='32';40='main';48='main';60='main';64='main';72='main';80='main';96='main';128='main';256='main'}
$imgs=@()
foreach($n in $map.Keys){
  $file="$Dir\$($map[[object]$n])-$n.png"
  if($n -eq 256){ $imgs+= ,([IO.File]::ReadAllBytes($file)); continue }
  $bmp=[System.Drawing.Bitmap]::new($file); $ms=[IO.MemoryStream]::new(); $bw=[IO.BinaryWriter]::new($ms)
  $bw.Write([int]40); $bw.Write([int]$n); $bw.Write([int]($n*2)); $bw.Write([int16]1); $bw.Write([int16]32); $bw.Write([int]0); $bw.Write([int]($n*$n*4)); $bw.Write([int]0); $bw.Write([int]0); $bw.Write([int]0); $bw.Write([int]0)
  for($y=$n-1;$y -ge 0;$y--){ for($x=0;$x -lt $n;$x++){ $c=$bmp.GetPixel($x,$y); $bw.Write([byte]$c.B); $bw.Write([byte]$c.G); $bw.Write([byte]$c.R); $bw.Write([byte]$c.A) } }
  $stride=[int]([Math]::Ceiling($n/32)*4); $bw.Write((New-Object byte[] ($stride*$n)))
  $bw.Flush(); $imgs+= ,($ms.ToArray()); $bmp.Dispose()
}
$o=[IO.MemoryStream]::new(); $w=[IO.BinaryWriter]::new($o)
$w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$imgs.Count)
$off=6+16*$imgs.Count; $i=0
foreach($n in $map.Keys){ $sz=$imgs[$i].Length; $d=[byte]($(if($n -ge 256){0}else{$n})); $w.Write($d); $w.Write($d); $w.Write([byte]0); $w.Write([byte]0); $w.Write([int16]1); $w.Write([int16]32); $w.Write([int]$sz); $w.Write([int]$off); $off+=$sz; $i++ }
foreach($b in $imgs){ $w.Write($b) }
$w.Flush(); [IO.File]::WriteAllBytes($Out,$o.ToArray())
