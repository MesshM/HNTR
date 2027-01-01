<#
Compila el segundo motor de HNTR: WingVIn (motor-vulkan) y su controlador gráfico, Mesa con sus parches.
Lo llama compilar-hntr.ps1; suelto deja la carpeta lista en -Salida, sin instalar nada:
  pwsh -File scripts\compilar-vulkan.ps1 -Build C:\Games\HNTR\build\vulkan -Salida C:\Games\HNTR\build\vulkan\listo

-Anterior es una carpeta vulkan ya instalada: si su controlador salió de los mismos parches y opciones, se copia
en vez de compilarlo otra vez. -SoloMirar dice qué herramientas faltan y termina.

Baja de internet Mesa (gitlab.freedesktop.org), los paquetes de Rust y, en un entorno propio dentro de -Build,
los de Python que pide Mesa. Pide además: Visual Studio con C++, LLVM, glslang y WinFlexBison.
#>
#Requires -Version 7.4
param([string]$Build, [string]$Salida, [string]$Anterior, [string]$Cpu = 'x86-64-v3', [int]$Hilos = 12, [switch]$Paquete, [switch]$SoloMirar)
$ErrorActionPreference = 'Stop'; $PSNativeCommandUseErrorActionPreference = $true
$motor = Join-Path (Split-Path $PSScriptRoot) 'motor-vulkan'
$parche = Join-Path $motor 'patches\windows\mesa.patch'
$mesa = 'mesa-26.3.3'

function Buscar($Nombres, $Carpetas) {
    foreach ($n in $Nombres) {
        $c = Get-Command $n -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($c) { return $c.Source }
        foreach ($d in $Carpetas) {
            $f = Get-Item -Path (Join-Path $d $n) -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($f) { return $f.FullName }
        }
    }
}

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = if (Test-Path -LiteralPath $vswhere) { & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1 }
$winget = "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\*"
$clang = Buscar 'clang-cl.exe' @("$env:ProgramFiles\LLVM\bin", "$vs\VC\Tools\Llvm\x64\bin")
# Mesa lo busca con este nombre, que es el antiguo del mismo programa.
$glslang = Buscar 'glslangValidator.exe' @('C:\VulkanSDK\*\Bin', "$env:VULKAN_SDK\Bin", $winget, "$winget\bin")
$flex = Buscar 'win_flex.exe' @($winget, 'C:\ProgramData\chocolatey\bin')
$bison = Buscar 'win_bison.exe' @($winget, 'C:\ProgramData\chocolatey\bin')
$python = foreach ($c in Get-Command python -All -CommandType Application -ErrorAction SilentlyContinue) {
    # El python de la Tienda es solo un acceso directo a ella.
    if ($c.Source -notlike '*\WindowsApps\*') { $c.Source; break }
}
$faltan = @(
    if (-not $vs) { 'Visual Studio con «Desarrollo para el escritorio con C++»' }
    if (-not $clang) { 'LLVM (clang-cl y lld-link): winget install LLVM.LLVM' }
    if (-not $glslang) { 'glslang: winget install KhronosGroup.VulkanSDK' }
    if (-not $flex -or -not $bison) { 'WinFlexBison: winget install WinFlexBison.win_flex_bison' }
    if (-not $python) { 'Python 3: winget install Python.Python.3.14' }
    if (@('git', 'rustup' | Where-Object { Get-Command $_ -ErrorAction SilentlyContinue }).Count -ne 2) { 'Git y rustup' }
)
if ($faltan) { throw "Para compilar el motor Vulkan faltan:`n - $($faltan -join "`n - ")" }
if ($SoloMirar) { 'No falta nada para compilar el motor Vulkan.'; return }
if (-not $Build -or -not $Salida) { throw 'Indica -Build y -Salida.' }
New-Item -ItemType Directory -Force $Build, $Salida | Out-Null
$Build = (Resolve-Path -LiteralPath $Build).Path; $Salida = (Resolve-Path -LiteralPath $Salida).Path

# Lo que se cambie aquí no sale del guion.
$antes = @{}; Get-ChildItem env: | ForEach-Object { $antes[$_.Name] = $_.Value }
try {
    # El entorno de C++ de Visual Studio, para clang-cl, lld-link y el SDK de Windows.
    cmd /c "`"$vs\Common7\Tools\VsDevCmd.bat`" -arch=amd64 -host_arch=amd64 -no_logo && set" | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { Set-Item -LiteralPath "env:$($Matches[1])" -Value $Matches[2] }
    }
    $env:PATH = (@($clang, $glslang, $flex, $bison | ForEach-Object { Split-Path $_ } | Select-Object -Unique) + $env:PATH) -join ';'

    # 1. El controlador. Tarda, así que se reutiliza mientras no cambien parches ni opciones.
    $arq = if ($Paquete) { 'x86-64-v3' } else { $Cpu }
    $opciones = @('--buildtype', 'release', '-Db_ndebug=true', '-Dvulkan-drivers=amd', '-Dgallium-drivers=', '-Dplatforms=windows',
        '-Dllvm=disabled', '-Dgles1=disabled', '-Dgles2=disabled', '-Dopengl=false', '-Degl=disabled', '-Dvideo-codecs=', '-Dvulkan-layers=',
        '-Dtools=', '-Dspirv-tools=disabled', '-Dzlib:default_library=static', "-Dc_args=-march=$arq", "-Dcpp_args=-march=$arq", '-Db_vscrt=md')
    $huella = "$mesa $((Get-FileHash $parche -Algorithm SHA256).Hash) $($opciones -join ' ')"
    # Dos controladores distintos con la misma identidad comparten shaders guardados y pueden parar la gráfica.
    $identidad = [Convert]::ToHexString([Security.Cryptography.SHA1]::HashData([Text.Encoding]::UTF8.GetBytes($huella))).ToLower()
    $inst = Join-Path $Salida 'deps\mesa-inst'
    $hecho = if ($Anterior) { Join-Path $Anterior 'deps\mesa-inst' }
    # Si queda de otra vuelta, Copy-Item metería una carpeta dentro de la otra.
    if (Test-Path -LiteralPath $inst) { Remove-Item -LiteralPath $inst -Recurse -Force }
    if ($hecho -and (Get-Content -LiteralPath "$hecho\hntr-controlador.txt" -Raw -ErrorAction SilentlyContinue) -eq $huella -and (Test-Path -LiteralPath "$hecho\bin\vulkan_radeon.dll")) {
        New-Item -ItemType Directory -Force (Split-Path $inst) | Out-Null
        Copy-Item -LiteralPath $hecho $inst -Recurse -Force
        'Controlador: se reutiliza el instalado.'
    } else {
        $fuente = Join-Path $Build $mesa
        if (-not (Test-Path -LiteralPath "$fuente\.hntr-parcheado")) {
            if (Test-Path -LiteralPath $fuente) { Remove-Item -LiteralPath $fuente -Recurse -Force }
            git -c core.autocrlf=false clone -q --depth 1 --branch $mesa https://gitlab.freedesktop.org/mesa/mesa.git $fuente
            git -C $fuente apply --whitespace=nowarn $parche
            Set-Content -LiteralPath "$fuente\.hntr-parcheado" -Value $huella -NoNewline
        }
        $entorno = Join-Path $Build 'python'
        & $python -m venv $entorno
        & "$entorno\Scripts\python.exe" -m pip install -q --disable-pip-version-check 'meson>=1.4' ninja mako pyyaml packaging
        $env:PATH = "$entorno\Scripts;$env:PATH"
        $env:CC = 'clang-cl'; $env:CXX = 'clang-cl'; $env:CC_LD = 'lld-link'; $env:CXX_LD = 'lld-link'
        $obra = Join-Path $Build 'mesa-obra'
        if (Test-Path -LiteralPath $obra) { Remove-Item -LiteralPath $obra -Recurse -Force }
        meson setup $obra $fuente "-Dradv-build-id=$identidad" @opciones
        ninja -C $obra -j $Hilos
        $env:CC = $env:CXX = $env:CC_LD = $env:CXX_LD = $null
        $dll = Get-ChildItem -LiteralPath "$obra\src\amd\vulkan" -Filter '*vulkan_radeon*.dll' | Select-Object -First 1
        if (-not $dll) { throw 'Mesa compiló, pero no dejó vulkan_radeon.dll.' }
        New-Item -ItemType Directory -Force "$inst\bin", "$inst\share\vulkan\icd.d" | Out-Null
        Copy-Item -LiteralPath $dll.FullName "$inst\bin\vulkan_radeon.dll" -Force
        Copy-Item -LiteralPath "$fuente\docs\license.rst" "$inst\LICENCIA-Mesa.rst" -Force
        # Junto al programa, en rutas relativas: la carpeta se puede mover.
        @{ file_format_version = '1.0.1'; ICD = @{ library_path = '..\..\..\bin\vulkan_radeon.dll'; api_version = '1.4.0'; library_arch = '64' } } |
            ConvertTo-Json | Set-Content -LiteralPath "$inst\share\vulkan\icd.d\radeon_icd.x86_64.json"
        Set-Content -LiteralPath "$inst\hntr-controlador.txt" -Value $huella -NoNewline
    }

    # 2. El motor, sin su lanzador ni sus mods: de eso se ocupa HNTR. Usa el Rust de su rust-toolchain.toml.
    $env:RUSTUP_TOOLCHAIN = $null; $env:NVI_EXTRA_PLAN = $null
    $env:CARGO_TARGET_DIR = Join-Path $Build 'motor'
    $env:CC_x86_64_pc_windows_msvc = 'clang-cl'; $env:CXX_x86_64_pc_windows_msvc = 'clang-cl'
    $f = @("-Ctarget-cpu=$arq")
    if ($Paquete) {
        $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
        $f += "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$Build=build", "--remap-path-prefix=$motor=motor-vulkan", "--remap-path-prefix=$cargoHome=cargo", '-Clink-arg=/PDBALTPATH:%_PDB%'
        # Sin ella, el programa lleva escrita la carpeta donde se compiló.
        $env:PENGVIN_RELEASE_SOURCE = 'motor-vulkan\apps\pengvin'
    }
    # Separador propio de cargo: las rutas pueden llevar espacios.
    $env:RUSTFLAGS = $null; $env:CARGO_ENCODED_RUSTFLAGS = $f -join [char]0x1f
    Push-Location $motor
    try { cargo build --release --locked -j $Hilos --target x86_64-pc-windows-msvc -p pengvin --no-default-features } finally { Pop-Location }
    Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\x86_64-pc-windows-msvc\release\pengvin.exe" "$Salida\hntr-vulkan.exe" -Force
    Copy-Item -LiteralPath "$motor\LICENSE", "$motor\THIRD-PARTY.md" $Salida -Force
} finally {
    Get-ChildItem env: | Where-Object { -not $antes.ContainsKey($_.Name) } | ForEach-Object { Remove-Item -LiteralPath "env:$($_.Name)" }
    foreach ($n in $antes.Keys) { Set-Item -LiteralPath "env:$n" -Value $antes[$n] }
}
"Motor Vulkan listo en $Salida"
