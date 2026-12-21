Add-Type -AssemblyName System.Drawing
[xml]$svg=Get-Content -Raw -LiteralPath 'vista_original.svg'
$bmp=New-Object System.Drawing.Bitmap(3200,1534)
$g=[System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::FromArgb(25,25,25))
$g.SmoothingMode='AntiAlias'
$colors=@('#0000ff','#00ff00','#ff0000','#ffff00','#ff00ff','#00ffff','#00ff00')
foreach($e in $svg.SelectNodes('//*')) {
 $coords=@()
 if($e.LocalName -eq 'line'){$coords=@([double]$e.x1,[double]$e.y1,[double]$e.x2,[double]$e.y2)}
 elseif($e.LocalName -in @('polyline','polygon')){$coords=@(($e.points -split '[, ]+' | Where-Object {$_ -ne ''}) | ForEach-Object {[double]$_})}
 if($coords.Count -ge 4){$idx=[int]($e.class -replace 'cls-','')-1;$pen=New-Object System.Drawing.Pen([System.Drawing.ColorTranslator]::FromHtml($colors[$idx]),0.6);$p=New-Object 'System.Drawing.PointF[]' ($coords.Count/2);for($i=0;$i -lt $p.Length;$i++){$p[$i]=[System.Drawing.PointF]::new($coords[$i*2]*2,$coords[$i*2+1]*2)};$g.DrawLines($pen,$p);$pen.Dispose()}
}
$bmp.Save((Join-Path $PWD 'vista_original.png'));$g.Dispose();$bmp.Dispose()
