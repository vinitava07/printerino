using namespace System.Drawing
using namespace System.Drawing.Drawing2D
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'

function Write-PrinterinoIcon([string]$name, [string]$output) {
    $sprite = [Bitmap]::new("$PSScriptRoot\$name.png")
    $sizes = 16,20,24,32,40,48,64,128,256
    $stream = [IO.MemoryStream]::new()
    $writer = [IO.BinaryWriter]::new($stream)
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $offset = 6 + 16 * $sizes.Count
    $images = [Collections.Generic.List[byte[]]]::new()
    foreach ($size in $sizes) {
        $bmp = [Bitmap]::new($size,$size)
        $g = [Graphics]::FromImage($bmp)
        $g.InterpolationMode = [InterpolationMode]::NearestNeighbor
        $g.PixelOffsetMode = [PixelOffsetMode]::Half
        $g.DrawImage($sprite,0,0,$size,$size)
        $mem = [IO.MemoryStream]::new()
        $bmp.Save($mem,[Imaging.ImageFormat]::Png)
        $images.Add($mem.ToArray())
        if ($size -eq 256 -and $output -eq 'app') {
            [IO.File]::WriteAllBytes("$PSScriptRoot\icon.png",$mem.ToArray())
        }
        $writer.Write([byte]($size%256))
        $writer.Write([byte]($size%256))
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$mem.Length)
        $writer.Write([uint32]$offset)
        $offset += $mem.Length
        $g.Dispose()
        $bmp.Dispose()
        $mem.Dispose()
    }
    foreach ($bytes in $images) { $writer.Write($bytes) }
    [IO.File]::WriteAllBytes("$PSScriptRoot\$output.ico",$stream.ToArray())
    $writer.Dispose()
    $sprite.Dispose()
}

Write-PrinterinoIcon ghost app
Write-PrinterinoIcon cat cat
Write-PrinterinoIcon camera camera
Write-PrinterinoIcon frog frog
Write-PrinterinoIcon bunny bunny
