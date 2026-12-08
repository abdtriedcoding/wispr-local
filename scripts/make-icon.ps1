Add-Type -AssemblyName System.Drawing

$outDir = Join-Path (Split-Path $PSScriptRoot -Parent) "app\assets"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

function New-RoundedPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $d = $r * 2
    $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $gp.AddArc($x, $y, $d, $d, 180, 90)
    $gp.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $gp.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $gp.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $gp.CloseFigure()
    return $gp
}

function Get-BezierPoints([float[]]$p0, [float[]]$p1, [float[]]$p2, [float[]]$p3, [int]$steps) {
    $pts = New-Object System.Collections.Generic.List[System.Drawing.PointF]
    for ($i = 0; $i -le $steps; $i++) {
        $t = $i / $steps
        $u = 1 - $t
        $x = $u * $u * $u * $p0[0] + 3 * $u * $u * $t * $p1[0] + 3 * $u * $t * $t * $p2[0] + $t * $t * $t * $p3[0]
        $y = $u * $u * $u * $p0[1] + 3 * $u * $u * $t * $p1[1] + 3 * $u * $t * $t * $p2[1] + $t * $t * $t * $p3[1]
        $pts.Add([System.Drawing.PointF]::new([float]$x, [float]$y))
    }
    return $pts
}

function New-Mark([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    # Warm ink tile.
    $tile = New-RoundedPath 0 0 $size $size ($size * 0.235)
    $rect = New-Object System.Drawing.RectangleF 0, 0, $size, $size
    $bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $rect,
        [System.Drawing.Color]::FromArgb(255, 32, 32, 25),
        [System.Drawing.Color]::FromArgb(255, 13, 13, 11),
        90.0)
    $g.FillPath($bg, $tile)

    $sheenRect = New-Object System.Drawing.RectangleF 0, 0, $size, ($size * 0.5)
    $sheen = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $sheenRect,
        [System.Drawing.Color]::FromArgb(20, 255, 244, 226),
        [System.Drawing.Color]::FromArgb(0, 255, 244, 226),
        90.0)
    $g.FillPath($sheen, $tile)

    $border = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(44, 255, 240, 215)), ([float][Math]::Max(1, $size * 0.006))
    $g.DrawPath($border, $tile)

    # The wave mark: two soft valleys, ending in a signal dot.
    $inset = $size * 0.18
    $span = $size - 2 * $inset
    $px = { param($f) [float]($inset + $span * $f) }
    $start = @((& $px 0.06), (& $px 0.30))
    $mid = @((& $px 0.50), (& $px 0.50))
    $end = @((& $px 0.94), (& $px 0.30))
    $points = New-Object System.Collections.Generic.List[System.Drawing.PointF]
    $first = Get-BezierPoints $start @((& $px 0.24), (& $px 0.86)) @((& $px 0.34), (& $px 0.86)) $mid 22
    foreach ($p in $first) { $points.Add($p) }
    $second = Get-BezierPoints $mid @((& $px 0.66), (& $px 0.86)) @((& $px 0.76), (& $px 0.86)) $end 22
    foreach ($p in $second) { $points.Add($p) }

    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 241, 236, 225)), ([float]($size * 0.075))
    $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $g.DrawLines($pen, $points.ToArray())

    $dotR = $size * 0.05
    $dotBrush = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 255, 122, 69))
    $g.FillEllipse($dotBrush, $end[0] - $dotR, $end[1] - $dotR, $dotR * 2, $dotR * 2)

    $g.Dispose()
    return $bmp
}

$sizes = @(256, 128, 64, 48, 32, 16)
$images = @{}
foreach ($s in $sizes) { $images[$s] = New-Mark $s }

$images[256].Save((Join-Path $outDir "icon.png"), [System.Drawing.Imaging.ImageFormat]::Png)
$images[32].Save((Join-Path $outDir "icon-32.png"), [System.Drawing.Imaging.ImageFormat]::Png)

# Multi-resolution ICO with PNG-compressed entries (Vista and later).
$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)
$bw.Write([UInt16]0)
$bw.Write([UInt16]1)
$bw.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
$payloads = @()
foreach ($s in $sizes) {
    $pngMs = New-Object System.IO.MemoryStream
    $images[$s].Save($pngMs, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $pngMs.ToArray()
    $payloads += , $bytes
    $dim = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([Byte]$dim)
    $bw.Write([Byte]$dim)
    $bw.Write([Byte]0)
    $bw.Write([Byte]0)
    $bw.Write([UInt16]1)
    $bw.Write([UInt16]32)
    $bw.Write([UInt32]$bytes.Length)
    $bw.Write([UInt32]$offset)
    $offset += $bytes.Length
}
foreach ($bytes in $payloads) { $bw.Write($bytes) }
$bw.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $outDir "icon.ico"), $ms.ToArray())
$bw.Dispose()

foreach ($s in $sizes) { $images[$s].Dispose() }
Get-ChildItem $outDir | Select-Object Name, Length
