param([string]$Validator = (Join-Path $PSScriptRoot '../tools/Bin/spirv-val.exe'), [string]$PengVin = (Join-Path $PSScriptRoot '../../../PengVIn-main'))
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $validatorPath = (Resolve-Path -LiteralPath $Validator).Path
    # The patched translator is a copy under target. PengVIn-main stays as it is.
    $copy = 'target/pv'
    if (Test-Path $copy) { Remove-Item $copy -Recurse -Force }
    New-Item -ItemType Directory "$copy/crates" | Out-Null
    Copy-Item "$PengVin/crates/pengvin-shader" "$copy/crates/" -Recurse
    $manifest = [IO.File]::ReadAllText("$PengVin/Cargo.toml")
    $manifest = [regex]::new('members = \[.*?\]', 'Singleline').Replace($manifest, 'members = ["crates/pengvin-shader"]', 1)
    # Two packages of one name need different versions.
    $manifest = $manifest -replace '(?m)^version = "(\d+\.\d+\.\d+)"', 'version = "$1-hntr"'
    [IO.File]::WriteAllText("$PWD/$copy/Cargo.toml", $manifest)
    Push-Location $copy
    try { git -c core.autocrlf=false --git-dir=. apply -p1 ../../directory.patch --whitespace=nowarn } finally { Pop-Location }
    if ($LASTEXITCODE) { throw 'directory.patch does not apply' }
    # Isolated compatibility experiment only. PengVIn specifies rustc >= 1.100.
    cargo +1.98.1 run --offline --locked --ignore-rust-version -- $validatorPath
    if ($LASTEXITCODE) { throw "Translation or validation failed ($LASTEXITCODE)" }
} finally {
    Pop-Location
}
