$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$AssetsDir = Join-Path $ScriptDir "Assets"
$StoreDir = Join-Path $ScriptDir "..\store"
New-Item -ItemType Directory -Force -Path $AssetsDir, $StoreDir | Out-Null
$StoreDir = (Resolve-Path $StoreDir).Path

function New-RoundedPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $d = $r * 2
    if ($d -le 0) {
        $p.AddRectangle([System.Drawing.RectangleF]::new($x, $y, $w, $h))
        return $p
    }
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function Render-FocusDimIcon([int]$w, [int]$h, [string]$outPath, [bool]$withPlate = $true) {
    $bmp = [System.Drawing.Bitmap]::new($w, $h, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $s = [float][Math]::Min($w, $h)
    $cx = [float]($w / 2.0)
    $cy = [float]($h / 2.0)

    $outerSize = [float]($s * 0.78)
    $ox = [float]($cx - $outerSize / 2.0)
    $oy = [float]($cy - $outerSize / 2.0)
    $or = [float][Math]::Max(2.0, $outerSize * 0.22)

    $outerPath = New-RoundedPath $ox $oy $outerSize $outerSize $or
    if ($withPlate) {
        $outerBrush = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
            [System.Drawing.PointF]::new($ox, $oy),
            [System.Drawing.PointF]::new([float]($ox + $outerSize), [float]($oy + $outerSize)),
            [System.Drawing.Color]::FromArgb(255, 28, 38, 56),
            [System.Drawing.Color]::FromArgb(255, 14, 19, 30)
        )
        $g.FillPath($outerBrush, $outerPath)
        $outerPen = [System.Drawing.Pen]::new([System.Drawing.Color]::FromArgb(230, 108, 136, 174), [float][Math]::Max(1.0, $s * 0.04))
        $g.DrawPath($outerPen, $outerPath)
        $outerBrush.Dispose(); $outerPen.Dispose()
    } else {
        $outerBrush = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(245, 22, 29, 44))
        $g.FillPath($outerBrush, $outerPath)
        $outerPen = [System.Drawing.Pen]::new([System.Drawing.Color]::FromArgb(230, 108, 136, 174), [float][Math]::Max(1.0, $s * 0.045))
        $g.DrawPath($outerPen, $outerPath)
        $outerBrush.Dispose(); $outerPen.Dispose()
    }
    $outerPath.Dispose()

    if ($s -ge 32) {
        $glowSize = [float]($outerSize * 0.62)
        $gx = [float]($cx - $glowSize / 2.0)
        $gy = [float]($cy - $glowSize / 2.0)
        $gp = New-RoundedPath $gx $gy $glowSize $glowSize ([float]($glowSize * 0.24))
        $gb = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(105, 96, 205, 255))
        $g.FillPath($gb, $gp)
        $gb.Dispose(); $gp.Dispose()
    }

    $innerSize = [float]($outerSize * 0.48)
    $ix = [float]($cx - $innerSize / 2.0)
    $iy = [float]($cy - $innerSize / 2.0)
    $ir = [float][Math]::Max(1.5, $innerSize * 0.22)
    $innerPath = New-RoundedPath $ix $iy $innerSize $innerSize $ir
    $innerBrush = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
        [System.Drawing.PointF]::new($ix, $iy),
        [System.Drawing.PointF]::new([float]($ix + $innerSize), [float]($iy + $innerSize)),
        [System.Drawing.Color]::FromArgb(255, 255, 255, 255),
        [System.Drawing.Color]::FromArgb(255, 206, 240, 255)
    )
    $g.FillPath($innerBrush, $innerPath)
    $innerBrush.Dispose(); $innerPath.Dispose()

    $bmp.Save($outPath, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose()
    $bmp.Dispose()
}

$scales = @(100, 125, 150, 200, 400)
$baseTiles = @(
    @{ Name = "StoreLogo";         W = 50;  H = 50 },
    @{ Name = "Square44x44Logo";   W = 44;  H = 44 },
    @{ Name = "Square71x71Logo";   W = 71;  H = 71 },
    @{ Name = "Square150x150Logo"; W = 150; H = 150 },
    @{ Name = "Wide310x150Logo";   W = 310; H = 150 },
    @{ Name = "Square310x310Logo"; W = 310; H = 310 }
)

foreach ($tile in $baseTiles) {
    Render-FocusDimIcon $tile.W $tile.H (Join-Path $AssetsDir "$($tile.Name).png") $true
    foreach ($sc in $scales) {
        $sw = [int][Math]::Round($tile.W * $sc / 100.0)
        $sh = [int][Math]::Round($tile.H * $sc / 100.0)
        Render-FocusDimIcon $sw $sh (Join-Path $AssetsDir "$($tile.Name).scale-$sc.png") $true
    }
}

foreach ($ts in @(16, 24, 32, 48, 256)) {
    Render-FocusDimIcon $ts $ts (Join-Path $AssetsDir "Square44x44Logo.targetsize-$ts.png") $false
    Render-FocusDimIcon $ts $ts (Join-Path $AssetsDir "Square44x44Logo.targetsize-$($ts)_altform-unplated.png") $false
}

Render-FocusDimIcon 300 300 (Join-Path $StoreDir "StoreLogo_300x300.png") $true
Write-Host "Generated MSIX and Microsoft Store PNG assets cleanly."
