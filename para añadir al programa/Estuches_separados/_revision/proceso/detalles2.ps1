Add-Type -AssemblyName System.Drawing
$bmp=[System.Drawing.Bitmap]::FromFile((Join-Path $PWD 'vista_original.png'))
foreach($r in @(@('detalle_57',1118,421,80,55),@('detalle_66',865,510,85,85))){$rect=[System.Drawing.Rectangle]::new($r[1]*2,$r[2]*2,$r[3]*2,$r[4]*2);$crop=$bmp.Clone($rect,$bmp.PixelFormat);$large=New-Object System.Drawing.Bitmap($crop,($crop.Width*4),($crop.Height*4));$large.Save((Join-Path $PWD ($r[0]+'.png')));$large.Dispose();$crop.Dispose()};$bmp.Dispose()
