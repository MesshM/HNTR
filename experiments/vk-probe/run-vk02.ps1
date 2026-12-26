# VK-02 tests. Dedicated PowerShell process, no machine or user environment changes.
# -Test memory | spirv | present | fsr | bench | all
param([ValidateSet('memory','spirv','present','fsr','bench','all')][string]$Test = 'all', [string]$ToolDir = (Join-Path $PSScriptRoot '../tools/Bin'))
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$tool = (Resolve-Path $ToolDir).Path
foreach ($k in 'kernel.spv','kernel.dxil') { if (!(Test-Path $k)) { throw "$k missing: run run.ps1 (VK-01) first" } }
function Check($what) { if ($LASTEXITCODE) { throw "$what failed ($LASTEXITCODE)" } }
foreach ($k in 'guest','sum','scene') {
    & "$tool/glslc.exe" --target-env=vulkan1.3 -O "$k.comp" -o "$k.spv"; Check "$k compilation"
}
foreach ($s in @(@('vs','vs_6_0','vs',@()), @('ps','ps_6_0','ps',@()), @('hdr','ps_6_0','ps',@('-D','HDR10')))) {
    & "$tool/dxc.exe" -spirv '-fspv-target-env=vulkan1.3' -T $s[1] -E $s[2] @($s[3]) triangle.hlsl -Fo "$($s[0]).spv"; Check "$($s[0]) compilation"
}
foreach ($k in 'guest','sum','scene','vs','ps','hdr') { & "$tool/spirv-val.exe" --target-env vulkan1.3 "$k.spv"; Check "$k validation" }
$env:VK_LAYER_PATH = $tool
$env:VK_LAYER_VALIDATE_SYNC = '1'
$names = if ($Test -eq 'all') { 'memory','spirv','present','fsr','bench' } else { ,$Test }
if ($names -contains 'bench' -or $names -contains 'fsr') { cargo build --release --locked --offline; Check 'release build' }
if ($Test -notin 'bench','fsr') { cargo test --locked --offline; Check 'unit tests'; cargo build --locked --offline; Check 'build' }
foreach ($n in $names) {
    # Timings run alone, optimized and without the validation layer.
    # AMD's own shaders raise validation messages, so FSR runs without the layer too
    # (`hntr-vk-probe fsr` keeps it on).
    if ($n -eq 'fsr') { & ./target/release/hntr-vk-probe.exe fsr fast }
    elseif ($n -eq 'bench') { & ./target/release/hntr-vk-probe.exe bench } else { & ./target/debug/hntr-vk-probe.exe $n }
    Check $n
}
