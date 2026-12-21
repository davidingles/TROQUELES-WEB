param([string]$Inventory='grupos_iniciales.json',[string]$Prefix='Inicial')
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$dir=Join-Path $PWD 'Bandejas_separadas/_revision'
$es=Get-Content -Raw -LiteralPath (Join-Path $dir 'elementos.json') | ConvertFrom-Json
$gs=Get-Content -Raw -LiteralPath (Join-Path $dir $Inventory) | ConvertFrom-Json
$font=New-Object System.Drawing.Font('Arial',12)
for($page=0;$page -lt [math]::Ceiling($gs.Count/16);$page++){
 $bmp=New-Object System.Drawing.Bitmap(1600,1440);$g=[System.Drawing.Graphics]::FromImage($bmp);$g.Clear([System.Drawing.Color]::FromArgb(30,34,38));$g.SmoothingMode='AntiAlias'
 for($j=0;$j -lt 16;$j++){$idx=$page*16+$j;if($idx -ge $gs.Count){break};$it=$gs[$idx];$x=($j%4)*400;$y=[math]::Floor($j/4)*360;$label=if($it.name){$it.name}else{[string]$it.n};$g.DrawString($label,$font,[System.Drawing.Brushes]::White,$x+10,$y+10);$b=if($it.fullBounds){$it.fullBounds}else{$it.b};$sc=[math]::Min(360/($b[2]-$b[0]+12),305/($b[3]-$b[1]+12));$ox=$x+200-($b[0]+$b[2])*$sc/2;$oy=$y+195-($b[1]+$b[3])*$sc/2
 foreach($i in $it.ids){$e=$es[$i];if($e.ps.Count -lt 2){continue};$parts=[System.Collections.Generic.List[object]]::new();if($e.parts){foreach($segment in $e.parts){$parts.Add($segment)}}else{$parts.Add($e.ps)};foreach($part in $parts){$points=New-Object 'System.Drawing.PointF[]' $part.Count;for($k=0;$k -lt $points.Length;$k++){$points[$k]=[System.Drawing.PointF]::new($part[$k][0]*$sc+$ox,$part[$k][1]*$sc+$oy)};$pen=New-Object System.Drawing.Pen([System.Drawing.ColorTranslator]::FromHtml($e.color),0.8);$g.DrawLines($pen,$points);$pen.Dispose()}}
 };$bmp.Save((Join-Path $dir ($Prefix+'_'+($page+1)+'.png')));$g.Dispose();$bmp.Dispose()
}
$font.Dispose()



