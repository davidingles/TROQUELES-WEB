Add-Type -AssemblyName System.Drawing
$bmp=[System.Drawing.Bitmap]::FromFile((Join-Path $PWD 'vista_original.png'))
foreach($r in @(@('detalle_c1',590,235,145,120),@('detalle_c3',805,380,220,115))){$rect=[System.Drawing.Rectangle]::new($r[1]*2,$r[2]*2,$r[3]*2,$r[4]*2);$crop=$bmp.Clone($rect,$bmp.PixelFormat);$large=New-Object System.Drawing.Bitmap($crop,($crop.Width*3),($crop.Height*3));$large.Save((Join-Path $PWD ($r[0]+'.png')));$large.Dispose();$crop.Dispose()};$bmp.Dispose()
