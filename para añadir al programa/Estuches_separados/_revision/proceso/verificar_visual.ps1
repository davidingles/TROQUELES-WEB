Add-Type -AssemblyName System.Drawing
$base=Join-Path $PWD 'Estuches_separados'
$items=Get-Content -Raw -LiteralPath (Join-Path $base '_revision/inventario.json') | ConvertFrom-Json
$font=New-Object System.Drawing.Font('Arial',13)
$labelFont=New-Object System.Drawing.Font('Arial',8)
for($sheet=0;$sheet -lt 5;$sheet++){
 $bmp=New-Object System.Drawing.Bitmap(1600,1440);$g=[System.Drawing.Graphics]::FromImage($bmp);$g.Clear([System.Drawing.Color]::FromArgb(35,35,35));$g.SmoothingMode='AntiAlias'
 for($j=0;$j -lt 16;$j++){
  $idx=$sheet*16+$j;if($idx -ge $items.Count){break};$it=$items[$idx];$x=($j%4)*400;$y=[math]::Floor($j/4)*360
  $g.DrawString($it.name,$font,[System.Drawing.Brushes]::White,$x+12,$y+10)
  [xml]$svg=Get-Content -Raw -LiteralPath (Join-Path $base $it.filename)
  $v=$it.viewBox;$sc=[math]::Min(365/$v[2],300/$v[3]);$ox=$x+200-($v[0]+$v[2]/2)*$sc;$oy=$y+195-($v[1]+$v[3]/2)*$sc
  foreach($e in $svg.SelectNodes('//*')){
   if($e.LocalName -notin @('polyline','polygon')){continue};$coords=@(($e.points -split '[, ]+' | Where-Object {$_ -ne ''}) | ForEach-Object {[double]$_});if($coords.Count -lt 4){continue}
   $p=New-Object 'System.Drawing.PointF[]' ($coords.Count/2);for($k=0;$k -lt $p.Length;$k++){$p[$k]=[System.Drawing.PointF]::new($coords[$k*2]*$sc+$ox,$coords[$k*2+1]*$sc+$oy)}
   if($e.fill -and $e.fill -ne 'none'){$brush=New-Object System.Drawing.SolidBrush([System.Drawing.ColorTranslator]::FromHtml($e.fill));if($p.Length -ge 3){$g.FillPolygon($brush,$p)};$brush.Dispose()}
   if($e.stroke){$pen=New-Object System.Drawing.Pen([System.Drawing.ColorTranslator]::FromHtml($e.stroke),0.8);if($e.LocalName -eq 'polygon'){$g.DrawPolygon($pen,$p)}else{$g.DrawLines($pen,$p)};$pen.Dispose()}
  }
 }
 $bmp.Save((Join-Path $base ('_revision/Vista_'+($sheet+1)+'.png')));$g.Dispose();$bmp.Dispose()
}
$orig=[System.Drawing.Bitmap]::FromFile((Join-Path $PWD 'vista_original.png'));$g=[System.Drawing.Graphics]::FromImage($orig);$g.SmoothingMode='AntiAlias'
foreach($it in $items){$b=$it.b;$g.DrawString($it.name,$labelFont,[System.Drawing.Brushes]::White,([single]($b[0]*2)),([single]($b[1]*2-16)))}
$orig.Save((Join-Path $base '_revision/Mapa_original.png'));$g.Dispose();$orig.Dispose();$font.Dispose();$labelFont.Dispose()
