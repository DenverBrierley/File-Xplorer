using namespace System.Drawing
using namespace System.Drawing.Drawing2D
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
function Gradient($top,$bottom,$a,$b) {
    [LinearGradientBrush]::new([Point]::new(0,$top),[Point]::new(0,$bottom),[ColorTranslator]::FromHtml($a),[ColorTranslator]::FromHtml($b))
}
function RoundPanel($x,$y,$w,$h,$r,$brush) {
    $p=[GraphicsPath]::new()
    $p.AddArc($x,$y,$r,$r,180,90)
    $p.AddArc(($x+$w-$r),$y,$r,$r,270,90)
    $p.AddArc(($x+$w-$r),($y+$h-$r),$r,$r,0,90)
    $p.AddArc($x,($y+$h-$r),$r,$r,90,90)
    $p.CloseFigure()
    $g.FillPath($brush,$p)
    $p.Dispose()
    $brush.Dispose()
}
$master=[Bitmap]::new(1024,1024)
$g=[Graphics]::FromImage($master)
$g.ScaleTransform(4,4)
$g.SmoothingMode='AntiAlias'
$back=Gradient 20 114 '#FFCB62' '#F47814'
RoundPanel 11 24 97 92 34 (Gradient 20 114 '#FFCB62' '#F47814')
$g.FillPolygon($back,[Point[]]@('84,24','96,25','102,28','126,49','89,60'))
RoundPanel 11 47 234 173 32 $back
RoundPanel 24 64 208 115 20 (Gradient 63 98 '#FFFFFB' '#BFC7D7')
RoundPanel 5 79 246 154 38 (Gradient 78 233 '#838B9A' '#181C26')
RoundPanel 7 82 242 148 34 (Gradient 80 231 '#444D5F' '#191D28')
$points=[Point[]]@('70,102','108,102','129,132','151,102','188,102','149,154','189,209','150,209','128,177','104,209','67,209','108,154')
$g.FillPolygon((Gradient 101 210 '#FFAC41' '#FF600D'),$points)
$g.Dispose()
$sizes=16,20,24,32,40,48,64,96,128,256
$file=[IO.BinaryWriter]::new([IO.File]::Create("$PSScriptRoot/xplorer.ico"))
$file.Write([uint16]0)
$file.Write([uint16]1)
$file.Write([uint16]$sizes.Count)
$data=[IO.MemoryStream]::new()
foreach($n in $sizes){
    $bmp=[Bitmap]::new($n,$n)
    $gr=[Graphics]::FromImage($bmp)
    $gr.InterpolationMode='HighQualityBicubic'
    $gr.PixelOffsetMode='Half'
    $gr.DrawImage($master,0,0,$n,$n)
    $gr.Dispose()
    $stream=[IO.MemoryStream]::new()
    $bmp.Save($stream,[Imaging.ImageFormat]::Png)
    if($n -eq 256){[IO.File]::WriteAllBytes("$PSScriptRoot/xplorer.png",$stream.ToArray())}
    $file.Write([byte]($n%256))
    $file.Write([byte]($n%256))
    $file.Write([uint16]0)
    $file.Write([uint16]1)
    $file.Write([uint16]32)
    $file.Write([uint32]$stream.Length)
    $file.Write([uint32](6+16*$sizes.Count+$data.Length))
    $stream.WriteTo($data)
    $stream.Dispose()
    $bmp.Dispose()
}
$file.Write($data.ToArray())
$file.Dispose()
$data.Dispose()
$master.Dispose()
