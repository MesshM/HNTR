# Remakes the SPIR-V kept beside the sources. Only needed after a change here:
# a normal build uses the kept files and needs no Vulkan SDK.
param([Parameter(Mandatory)][string]$ToolDir)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
# Parameters at binding 0, then the buffers read, then those written.
& "$ToolDir/dxc.exe" -spirv '-fspv-target-env=vulkan1.3' -T cs_6_0 -E main -fvk-b-shift 0 0 -fvk-t-shift 1 0 -fvk-u-shift 2 0 detile.hlsl -Fo detile.spv
if ($LASTEXITCODE) { throw 'compilation failed' }
& "$ToolDir/spirv-val.exe" --target-env vulkan1.3 detile.spv
if ($LASTEXITCODE) { throw 'validation failed' }
& "$ToolDir/glslc.exe" --target-env=vulkan1.3 -O rays.comp -o rays.spv
if ($LASTEXITCODE) { throw 'compilation failed' }
& "$ToolDir/spirv-val.exe" --target-env vulkan1.3 rays.spv
if ($LASTEXITCODE) { throw 'validation failed' }
foreach ($s in 'raster.vert','raster.frag') {
    & "$ToolDir/glslc.exe" --target-env=vulkan1.3 -O $s -o "$s.spv"
    if ($LASTEXITCODE) { throw 'compilation failed' }
    & "$ToolDir/spirv-val.exe" --target-env vulkan1.3 "$s.spv"
    if ($LASTEXITCODE) { throw 'validation failed' }
}
