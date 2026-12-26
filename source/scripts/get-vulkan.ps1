<#
Instala las bibliotecas del modo Vulkan en la carpeta `vulkan` junto a vodka.exe.
vkd3d-proton 3.2 (LGPL-2.1) y DXVK 3.2.1 (zlib), de sus publicaciones oficiales en
GitHub, con su SHA-256 fijado. No toca nada de DirectX 12.
Uso: .\get-vulkan.ps1 -Destino 'C:\ruta\de\la\carpeta\de\vodka.exe'
#>
param([Parameter(Mandatory)][string]$Destino)
$ErrorActionPreference = 'Stop'
if (!(Test-Path -LiteralPath (Join-Path $Destino 'vodka.exe'))) { throw "No hay vodka.exe en $Destino" }
$packages = @(
    @{ Url = 'https://github.com/HansKristian-Work/vkd3d-proton/releases/download/v3.2/vkd3d-proton-3.2.tar.zst'
       Sha = '48c7bec7ce0846d045d97998a66a9d1a34bc7643ef6dae75a3cb81e810d08d9b'
       License = 'https://raw.githubusercontent.com/HansKristian-Work/vkd3d-proton/v3.2/LICENSE'; Name = 'vkd3d-proton'
       Files = 'vkd3d-proton-3.2/x64/d3d12.dll', 'vkd3d-proton-3.2/x64/d3d12core.dll' },
    @{ Url = 'https://github.com/doitsujin/dxvk/releases/download/v3.2.1/dxvk-3.2.1.tar.gz'
       Sha = '18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c'
       License = 'https://raw.githubusercontent.com/doitsujin/dxvk/v3.2.1/LICENSE'; Name = 'dxvk'
       Files = , 'dxvk-3.2.1/x64/dxgi.dll' }
)
$temp = Join-Path ([IO.Path]::GetTempPath()) ('hntr-vulkan-' + [guid]::NewGuid())
$folder = Join-Path $Destino 'vulkan'
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    foreach ($p in $packages) {
        $archive = Join-Path $temp (Split-Path $p.Url -Leaf)
        Invoke-WebRequest -Uri $p.Url -OutFile $archive
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $p.Sha) { throw "$($p.Name): la suma no coincide. No se ha instalado nada." }
        # El tar de Windows, que lee también zstd.
        & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $temp
        if ($LASTEXITCODE) { throw "$($p.Name): no se pudo extraer" }
        Invoke-WebRequest -Uri $p.License -OutFile (Join-Path $temp "$($p.Name)-LICENSE.txt")
    }
    New-Item -ItemType Directory -Force -Path $folder | Out-Null
    foreach ($p in $packages) {
        foreach ($f in $p.Files) { Copy-Item -LiteralPath (Join-Path $temp $f) -Destination $folder -Force }
        Copy-Item -LiteralPath (Join-Path $temp "$($p.Name)-LICENSE.txt") -Destination $folder -Force
    }
    Get-ChildItem -LiteralPath $folder | Get-FileHash | Select-Object Hash, @{ n = 'Archivo'; e = { Split-Path $_.Path -Leaf } }
} finally { Remove-Item -LiteralPath $temp -Recurse -Force }
