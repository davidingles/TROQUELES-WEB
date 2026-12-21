Add-Type -AssemblyName System.Drawing
$rev=Join-Path $PWD 'Bandejas_separadas/_revision'
$es=Get-Content -Raw -LiteralPath (Join-Path $rev 'elementos.json') | ConvertFrom-Json
$gs=Get-Content -Raw -LiteralPath (Join-Path $rev 'inventario.json') | ConvertFrom-Json
$bmp=New-Object System.Drawing.Bitmap(4000,2200);$g=[System.Drawing.Graphics]::FromImage($bmp);$g.Clear([System.Drawing.Color]::FromArgb(30,34,38));$g.SmoothingMode='AntiAlias';$sc=0.31;$ox=2050;$oy=1090
foreach($e in $es){$parts=[System.Collections.Generic.List[object]]::new();if($e.parts){foreach($segment in $e.parts){$parts.Add($segment)}}else{$parts.Add($e.ps)};foreach($part in $parts){if($part.Count -lt 2){continue};$points=New-Object 'System.Drawing.PointF[]' $part.Count;for($k=0;$k -lt $points.Length;$k++){$points[$k]=[System.Drawing.PointF]::new($part[$k][0]*$sc+$ox,$part[$k][1]*$sc+$oy)};$pen=New-Object System.Drawing.Pen([System.Drawing.ColorTranslator]::FromHtml($e.color),0.65);$g.DrawLines($pen,$points);$pen.Dispose()}}
$font=New-Object System.Drawing.Font('Arial',11,[System.Drawing.FontStyle]::Bold)
foreach($it in $gs){$b=$it.b;$label=$it.name.Replace('Sin_calibre','SC').Replace('_Bandeja_','-');$x=[single]($b[0]*$sc+$ox);$y=[single]($b[1]*$sc+$oy-20);$size=$g.MeasureString($label,$font);$g.FillRectangle([System.Drawing.Brushes]::Black,$x,$y,$size.Width,$size.Height);$g.DrawString($label,$font,[System.Drawing.Brushes]::White,$x,$y)}
$g.DrawString('SC = Sin calibre indicado. Los numeros corresponden a los archivos del catalogo.',$font,[System.Drawing.Brushes]::White,100,2100)
$bmp.Save((Join-Path $rev 'Mapa_original.png'));$font.Dispose();$g.Dispose();$bmp.Dispose()
