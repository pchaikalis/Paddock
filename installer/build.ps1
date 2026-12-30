# Builds target\installer\Paddock-Setup-<version>.exe and its checksum. Needs Rust and Inno Setup 6.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "(.+?)"').Groups[1].Value
$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 is not installed: winget install JRSoftware.InnoSetup' }

# These replace the flags in .cargo\config.toml. The others keep the names of this PC's folders out of the program.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
$env:CARGO_ENCODED_RUSTFLAGS = '-Ctarget-feature=+crt-static', "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$rustup=rustup", "--remap-path-prefix=$root=paddock" -join [char]0x1F
$env:CARGO_TARGET_DIR = "$root\target\installer\build"
cargo build --release --locked --manifest-path "$root\Cargo.toml"
if ($LASTEXITCODE) { throw 'The program was not built.' }

$program = "$env:CARGO_TARGET_DIR\release\paddock.exe"
$text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($program))
if ($text.IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw 'The program contains the path of your user folder.' }
if ($text.IndexOf('VCRUNTIME140', [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw 'The program needs VCRUNTIME140.dll.' }

& $iscc /Qp "/DVersion=$version" "/DProgram=$program" "$PSScriptRoot\paddock.iss"
if ($LASTEXITCODE) { throw 'The installer was not built.' }
$name = "Paddock-Setup-$version.exe"
$hash = (Get-FileHash "$root\target\installer\$name" -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$root\target\installer\$name.sha256", "$hash  $name`n")
"$name  $hash"
