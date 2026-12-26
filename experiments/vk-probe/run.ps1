# Run in a dedicated PowerShell process. No machine or user environment changes.
param([string]$ToolDir = (Join-Path $PSScriptRoot '../tools/Bin'), [string]$WindowsDxc = 'C:/Program Files (x86)/Windows Kits/10/bin/10.0.26100.0/x64/dxc.exe')
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$tool=(Resolve-Path $ToolDir).Path
$dx=(Resolve-Path $WindowsDxc).Path
& $dx -T cs_6_0 -E main kernel.hlsl -Fo kernel.dxil
if($LASTEXITCODE){throw 'DXIL compilation failed'}
& "$tool/dxc.exe" -spirv '-fspv-target-env=vulkan1.2' -T cs_6_0 -E main kernel.hlsl -Fo kernel.spv
if($LASTEXITCODE){throw 'SPIR-V compilation failed'}
& "$tool/spirv-val.exe" --target-env vulkan1.3 kernel.spv
if($LASTEXITCODE){throw 'SPIR-V validation failed'}
$env:VK_LAYER_PATH=$tool
$env:VK_LAYER_VALIDATE_SYNC='1'
cargo test --locked --offline
if($LASTEXITCODE){throw 'Unit test failure'}
cargo build --locked --offline
if($LASTEXITCODE){throw 'Build failed'}
& ./target/debug/hntr-vk-probe.exe
exit $LASTEXITCODE
