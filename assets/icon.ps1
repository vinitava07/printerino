using namespace System.Drawing
using namespace System.Drawing.Drawing2D
Add-Type -AssemblyName System.Drawing
Set-Location $PSScriptRoot
function New-RoundedPath([int]$x,[int]$y,[int]$w,[int]$h,[int]$d) {
    $path=[GraphicsPath]::new()
    $path.AddArc($x,$y,$d,$d,180,90)
    $path.AddArc(($x+$w-$d),$y,$d,$d,270,90)
    $path.AddArc(($x+$w-$d),($y+$h-$d),$d,$d,0,90)
    $path.AddArc($x,($y+$h-$d),$d,$d,90,90)
    $path.CloseFigure()
    return $path
}
$sizes=16,20,24,32,40,48,64,128,256
$stream=[IO.MemoryStream]::new()
$writer=[IO.BinaryWriter]::new($stream)
$writer.Write([uint16]0)
$writer.Write([uint16]1)
$writer.Write([uint16]$sizes.Count)
$offset=6+16*$sizes.Count
$images=[Collections.Generic.List[byte[]]]::new()
foreach ($size in $sizes) {
    $bmp=[Bitmap]::new($size,$size)
    $g=[Graphics]::FromImage($bmp)
    $g.SmoothingMode=[SmoothingMode]::AntiAlias
    $g.ScaleTransform(($size/256),($size/256))
    $bg=[LinearGradientBrush]::new([Point]::new(40,14),[Point]::new(195,245),[Color]::FromArgb(28,203,235),[Color]::FromArgb(55,61,201))
    $g.FillPath($bg,(New-RoundedPath 6 6 244 244 124))
    $navy=[SolidBrush]::new([Color]::FromArgb(15,32,76))
    $g.FillPath($navy,(New-RoundedPath 71 80 114 96 46))
    $pen=[Pen]::new([Color]::White,17)
    $pen.StartCap=$pen.EndCap=[LineCap]::Round
    $pen.LineJoin=[LineJoin]::Round
    for($i=0;$i -lt 4;$i++) {
        $g.DrawLines($pen,[Point[]]@([Point]::new(53,94),[Point]::new(53,68),[Point]::new(68,53),[Point]::new(94,53)))
        $g.TranslateTransform(128,128)
        $g.RotateTransform(90)
        $g.TranslateTransform(-128,-128)
    }
    $g.FillEllipse([Brushes]::White,93,107,16,23)
    $g.FillEllipse([Brushes]::White,147,107,16,23)
    $smile=[Pen]::new([Color]::FromArgb(94,233,255),9)
    $smile.StartCap=$smile.EndCap=[LineCap]::Round
    $g.DrawArc($smile,111,127,34,24,18,144)
    $mem=[IO.MemoryStream]::new()
    $bmp.Save($mem,[Imaging.ImageFormat]::Png)
    $images.Add($mem.ToArray())
    if ($size -eq 256) { [IO.File]::WriteAllBytes("$PSScriptRoot\icon.png",$mem.ToArray()) }
    $writer.Write([byte]($size%256))
    $writer.Write([byte]($size%256))
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([uint32]$mem.Length)
    $writer.Write([uint32]$offset)
    $offset+=$mem.Length
    foreach ($item in $g,$bmp,$pen,$navy,$bg,$smile,$mem) {$item.Dispose()}
}
foreach ($bytes in $images) {$writer.Write($bytes)}
[IO.File]::WriteAllBytes("$PSScriptRoot\app.ico",$stream.ToArray())
$writer.Dispose()
