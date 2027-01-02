# Refuses a tag that must not become a release. With -Out it also writes the text of the release: the notes
# with the checksum, without their title, and with each paragraph on one line, because GitHub keeps line ends.
param([Parameter(Mandatory)][string]$Tag, [string]$Root, [string]$Main = 'origin/main', [string]$Checksum, [string]$Out)
$ErrorActionPreference = 'Stop'
if (-not $Root) { $Root = Split-Path $PSScriptRoot }

$version = [regex]::Match([IO.File]::ReadAllText("$Root\Cargo.toml"), '(?m)^version = "(.+?)"').Groups[1].Value
if ($Tag -cne "v$version") { throw "The tag $Tag is not v$version, the version in Cargo.toml." }
git -C $Root merge-base --is-ancestor HEAD $Main
if ($LASTEXITCODE) { throw 'This commit is not on main.' }

$name = "docs\releases\$version.md"
if (-not (Test-Path "$Root\$name")) { throw "$name is missing." }
$lines = [IO.File]::ReadAllText("$Root\$name").Replace("`r`n", "`n").TrimEnd().Split("`n")
$title = "# Paddock $version"
if ($lines[0] -cne $title) { throw "$name does not start with `"$title`"." }
$place = 'SHA-256 OF THE PUBLISHED INSTALLER'
if (@($lines -ceq $place).Count -ne 1) { throw "$name needs the line `"$place`" once." }
if (-not $Out) { return }

$sum = [regex]::Match([IO.File]::ReadAllText($Checksum), '^[0-9a-f]{64}(?= )').Value
if (-not $sum) { throw 'The checksum file does not start with a SHA-256.' }
$text = New-Object Collections.Generic.List[string]
$code = $false
$open = $false # the last line can go on
foreach ($line in $lines | Select-Object -Skip 1) {
    $fence = $line.StartsWith('```')
    if ($code -or $fence) { $text.Add($line.Replace($place, $sum)); if ($fence) { $code = -not $code }; $open = $false; continue }
    if ($open -and $line.Trim() -and $line -notmatch '^\s*([-*] |\d+\. |#)') { $text[$text.Count - 1] += ' ' + $line.Trim(); continue }
    $text.Add($line)
    $open = $line.Trim() -and -not $line.StartsWith('#')
}
[IO.File]::WriteAllText($Out, ($text -join "`n").Trim() + "`n")
