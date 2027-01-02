# Tests release-notes.ps1 in a temporary repository. Needs git.
$ErrorActionPreference = 'Stop'
$script = "$PSScriptRoot\release-notes.ps1"
$root = Join-Path ([IO.Path]::GetTempPath()) "paddock-notes-$PID"
$script:failed = 0

function Write-Text($name, $text) {
    $path = Join-Path $root $name
    New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null
    [IO.File]::WriteAllText($path, $text)
}
function Invoke-Git { git -C $root -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false -c core.autocrlf=false @args | Out-Null; if ($LASTEXITCODE) { throw "git $args" } }
function Assert-Equal($name, $expected, $actual) {
    if ($expected -ceq $actual) { "ok    $name" } else { $script:failed++; "FAIL  $name`n  expected: $expected`n  got:      $actual" }
}
# The message of the refusal, or 'accepted'.
function Get-Refusal($tag, $more = @{}) {
    try { & $script -Tag $tag -Root $root -Main main @more | Out-Null; 'accepted' } catch { $_.Exception.Message }
}

$place = 'SHA-256 OF THE PUBLISHED INSTALLER'
$notes = "# Paddock 1.2.0`n`nFirst line`ngoes on.`n`n## New`n`n- One item`n  goes on.`n- Two`n`n1. Step`n   goes on.`n2. Next`n`n```````n$place`n```````n"
$expected = "First line goes on.`n`n## New`n`n- One item goes on.`n- Two`n`n1. Step goes on.`n2. Next`n`n```````n$('ab' * 32)`n```````n"
try {
    Write-Text 'Cargo.toml' "[package]`r`nname = `"paddock`"`r`nversion = `"1.2.0`"`r`n"
    Write-Text 'docs\releases\1.2.0.md' $notes
    Write-Text 'sum' "$('ab' * 32)  Paddock-Setup-1.2.0.exe`n"
    git init -q -b main $root
    Invoke-Git add .; Invoke-Git commit -qm one

    Assert-Equal 'the right tag' 'accepted' (Get-Refusal 'v1.2.0')
    Assert-Equal 'another version' 'The tag v1.3.0 is not v1.2.0, the version in Cargo.toml.' (Get-Refusal 'v1.3.0')
    Assert-Equal 'a test tag' 'The tag v1.2.0-test is not v1.2.0, the version in Cargo.toml.' (Get-Refusal 'v1.2.0-test')
    Assert-Equal 'no v' 'The tag 1.2.0 is not v1.2.0, the version in Cargo.toml.' (Get-Refusal '1.2.0')

    $out = @{ Checksum = "$root\sum"; Out = "$root\out.md" }
    Assert-Equal 'notes are written' 'accepted' (Get-Refusal 'v1.2.0' $out)
    Assert-Equal 'text of the notes' $expected ([IO.File]::ReadAllText("$root\out.md"))
    Write-Text 'docs\releases\1.2.0.md' $notes.Replace("`n", "`r`n")
    Get-Refusal 'v1.2.0' $out | Out-Null
    Assert-Equal 'the same from Windows line ends' $expected ([IO.File]::ReadAllText("$root\out.md"))
    Write-Text 'sum' 'not a checksum'
    Assert-Equal 'a broken checksum' 'The checksum file does not start with a SHA-256.' (Get-Refusal 'v1.2.0' $out)

    Write-Text 'docs\releases\1.2.0.md' $notes.Replace($place, 'x')
    Assert-Equal 'no place for the checksum' "docs\releases\1.2.0.md needs the line `"$place`" once." (Get-Refusal 'v1.2.0')
    Write-Text 'docs\releases\1.2.0.md' $notes.Replace('1.2.0', '1.1.0')
    Assert-Equal 'notes of another version' 'docs\releases\1.2.0.md does not start with "# Paddock 1.2.0".' (Get-Refusal 'v1.2.0')
    Remove-Item "$root\docs\releases\1.2.0.md"
    Assert-Equal 'no notes' 'docs\releases\1.2.0.md is missing.' (Get-Refusal 'v1.2.0')

    Write-Text 'docs\releases\1.2.0.md' $notes
    Invoke-Git switch -qc side; Invoke-Git commit -q --allow-empty -m two
    Assert-Equal 'a commit outside main' 'This commit is not on main.' (Get-Refusal 'v1.2.0')
} finally {
    if (Test-Path $root) { Remove-Item -Recurse -Force $root }
}
if ($script:failed) { throw "$($script:failed) failed" }
$global:LASTEXITCODE = 0 # the last refusal left git's 1, which GitHub would take for a failure
'all passed'
