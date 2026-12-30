# Draws paddock.ico: the four tiles of the tray icon on a dark plate, so it shows on any background.
Add-Type -AssemblyName System.Drawing
$pngs = foreach ($px in 16, 20, 24, 32, 40, 48, 64, 256) {
    $b = New-Object Drawing.Bitmap $px, $px
    $g = [Drawing.Graphics]::FromImage($b)
    $g.SmoothingMode = 'AntiAlias'
    $r = [math]::Max(2, $px / 5)
    $p = New-Object Drawing.Drawing2D.GraphicsPath
    $e = $px - 1
    $p.AddArc(0, 0, $r, $r, 180, 90); $p.AddArc($e - $r, 0, $r, $r, 270, 90)
    $p.AddArc($e - $r, $e - $r, $r, $r, 0, 90); $p.AddArc(0, $e - $r, $r, $r, 90, 90); $p.CloseFigure()
    $g.FillPath((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(0x2B, 0x2B, 0x30))), $p)
    $g.SmoothingMode = 'None'
    $gap = [math]::Max(1, [int]($px / 14)); $tile = [int]($px * 0.3); $at = [int](($px - 2 * $tile - $gap) / 2)
    foreach ($y in 0, 1) { foreach ($x in 0, 1) {
        $c = if ($x + $y -eq 0) { [Drawing.Color]::FromArgb(0x60, 0xA0, 0xD0) } else { [Drawing.Color]::FromArgb(0xF0, 0xF0, 0xF0) }
        $g.FillRectangle((New-Object Drawing.SolidBrush $c), $at + $x * ($tile + $gap), $at + $y * ($tile + $gap), $tile, $tile)
    } }
    $s = New-Object IO.MemoryStream; $b.Save($s, [Drawing.Imaging.ImageFormat]::Png)
    , @($px, $s.ToArray())
}
$o = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter $o
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$pngs.Count)
$at = 6 + 16 * $pngs.Count
foreach ($p in $pngs) {
    $size = [byte]($p[0] % 256)
    $w.Write($size); $w.Write($size); $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$p[1].Length); $w.Write([uint32]$at); $at += $p[1].Length
}
foreach ($p in $pngs) { $w.Write([byte[]]$p[1]) }
[IO.File]::WriteAllBytes("$PSScriptRoot\paddock.ico", $o.ToArray())
