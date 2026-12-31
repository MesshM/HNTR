<#
Compila HNTR y lo instala en una carpeta. Los archivos intermedios van a build\instalar,
que se borra al terminar. -Conservar la deja, para que la próxima compilación sea más rápida.
  pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR [-Juego 'C:\...\game']
Conserva partidas, ajustes, mods y texturas. DirectStorage, SDL3, D3D12Core, FSR y XeSS
no están en el repositorio: deben estar ya en el destino.

-Paquete crea ahí el .zip para publicar en vez de instalar: compila para cualquier procesador con AVX2
y no mete nada del juego (larp.exe es el juego convertido: lo hace cada usuario con su copia).
  pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Paquete C:\Games\HNTR\build\paquete

Perfil de uso (PGO), en dos vueltas. -Grabar instala una versión más lenta que apunta en esa carpeta qué partes
del motor se usan (con LLVM_PROFILE_FILE puesto al abrir HNTR). -Perfil compila la definitiva con lo grabado, ya
fusionado en un .profdata, y con enlace completo. -Compilador elige el Rust del motor: las dos vueltas y
llvm-profdata tienen que ser de la misma versión de LLVM.
  pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Grabar C:\Games\HNTR\build\perfil -Compilador stable
  pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Perfil C:\...\hntr.profdata -Compilador stable

El segundo motor (Vulkan) se compila con compilar-vulkan.ps1 y va a <destino>\vulkan. Pide más herramientas; las
que falten se dicen antes de empezar. -SinVulkan lo deja fuera y conserva el que haya instalado.
#>
#Requires -Version 7.4
param([Parameter(Mandatory)][string]$Destino, [string]$Juego, [string]$Cpu, [int]$Hilos = 12, [switch]$Conservar, [string]$Paquete, [string]$Fuente, [string]$Recetas, [string]$Grabar, [string]$Perfil, [string]$Compilador, [switch]$SinVulkan)
$ErrorActionPreference = 'Stop'; $PSNativeCommandUseErrorActionPreference = $true
$fuente = if ($Fuente) { (Resolve-Path $Fuente).Path } else { Split-Path $PSScriptRoot }
New-Item -ItemType Directory -Force $Destino | Out-Null
$Destino = (Resolve-Path $Destino).Path; $build = Join-Path $Destino 'build\instalar'; $tools = Join-Path $Destino 'tools'
if (-not $Paquete -and (Get-Process larp, HNTR, hntr-precompile, hntr-vulkan -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Destino\*" }) ) { throw 'Cierra HNTR y el juego antes de compilar.' }
if ($Grabar -and ($Perfil -or $Paquete)) { throw '-Grabar va solo: ni -Perfil ni -Paquete.' }
if ($Perfil) { $Perfil = (Resolve-Path -LiteralPath $Perfil).Path }
if (-not $Juego) {
    $anterior = Join-Path $Destino 'larp-game-dir.txt'
    if (-not (Test-Path -LiteralPath $anterior)) { throw 'En una instalación nueva, indica la carpeta de tu juego con -Juego.' }
    $Juego = (Get-Content -LiteralPath $anterior -Raw).Trim()
}
$titulo = 'game_scarlett_master.exe', 'scarlett.exe' | ForEach-Object { Join-Path $Juego $_ } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $titulo) { throw "No encuentro el juego en $Juego" }
$faltan = 'dstorage.dll', 'dstoragecore.dll', 'SDL3.dll', 'D3D12\D3D12Core.dll', 'bin\fsr\amd_fidelityfx_loader_dx12.dll' | Where-Object { -not (Test-Path -LiteralPath (Join-Path $Destino $_)) }
if ($faltan) { throw "Faltan en ${Destino}: $($faltan -join ', '). En el README está de dónde bajarlos." }
if (-not $SinVulkan) { & "$PSScriptRoot\compilar-vulkan.ps1" -SoloMirar }
if ($Paquete -and -not $Cpu) { $Cpu = 'x86-64-v3' }
# Zen 3 o Zen 4 (familia 25) se compila a medida; cualquier otro, para AVX2.
if (-not $Cpu) { $Cpu = if ((Get-CimInstance Win32_Processor | Select-Object -First 1).Caption -match 'AMD64 Family 25 ') { 'znver3' } else { 'x86-64-v3' } }
$marca = Join-Path $build '.compilacion-hntr'
if ((Test-Path -LiteralPath $build) -and ((Get-Content -LiteralPath $marca -Raw -ErrorAction SilentlyContinue) -ne $Destino -or (Get-Item -LiteralPath $build).LinkType)) { throw "$build ya existe y no es de HNTR. Muévela y vuelve a probar." }
New-Item -ItemType Directory -Force $build, $tools | Out-Null
Set-Content -LiteralPath $marca -Value $Destino -NoNewline

function Compilar($Carpeta, $Salida, [string[]]$Extra, $Flags, $Tipo = 'release') {
    $env:CARGO_TARGET_DIR = Join-Path $build $Salida; $env:RUSTFLAGS = $Flags
    if ($Paquete) {
        # Por --config se suman a los de cada .cargo\config.toml. Sin rutas de este equipo en los programas.
        $env:RUSTFLAGS = $null
        $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
        $f = @($Flags -split ' ' | Where-Object { $_ }) + "--remap-path-prefix=$env:USERPROFILE=~" + "--remap-path-prefix=$build=build" + "--remap-path-prefix=$fuente=hntr" + "--remap-path-prefix=$cargoHome=cargo" + '-Clink-arg=/PDBALTPATH:%_PDB%'
        $Extra += '--config', "target.x86_64-pc-windows-msvc.rustflags=[$(($f | ForEach-Object { "'$_'" }) -join ',')]"
    }
    # Con clang-cl a la vista, larp-hle cambia de descodificador de audio. LLVM es solo para el motor Vulkan.
    $ruta = $env:PATH
    $env:PATH = ($ruta -split ';' | Where-Object { $_ -and -not (Test-Path -LiteralPath (Join-Path $_ 'clang-cl.exe') -ErrorAction SilentlyContinue) }) -join ';'
    Push-Location $Carpeta
    try { cargo build --profile $Tipo --locked -j $Hilos @Extra } finally { Pop-Location; $env:PATH = $ruta; $env:RUSTFLAGS = $null; $env:CARGO_TARGET_DIR = $null }
}

# libdeflate de NVIDIA, en la versión que usa DirectStorage 1.3.
$baker = Join-Path $build 'src\larp-baker'; $commit = '8ba9502fb30d2bf728592d121f0d402e40c8cb05'
New-Item -ItemType Directory -Force (Split-Path $baker) | Out-Null
Copy-Item "$fuente\tools\larp-baker" (Split-Path $baker) -Recurse -Force
if (-not (Test-Path "$baker\vendor\libdeflate\lib")) {
    New-Item -ItemType Directory -Force "$baker\vendor\libdeflate" | Out-Null
    git -C "$baker\vendor\libdeflate" init -q
    git -C "$baker\vendor\libdeflate" fetch -q --depth 1 https://github.com/NVIDIA/libdeflate $commit
    git -C "$baker\vendor\libdeflate" checkout -q $commit
}

$zen = "-C target-cpu=$Cpu"
$tipo = 'release'; $rustAntes = $env:RUSTUP_TOOLCHAIN
if ($Grabar) { New-Item -ItemType Directory -Force $Grabar | Out-Null; $zen += " -Cprofile-generate=$((Resolve-Path -LiteralPath $Grabar).Path)" }
if ($Perfil) { $zen += " -Cprofile-use=$Perfil"; $tipo = 'dist' }
if ($Compilador) { $env:RUSTUP_TOOLCHAIN = $Compilador }
try { Compilar $fuente 'motor' @('-p', 'larp', '-p', 'larp-shader-baker') $zen $tipo } finally { $env:RUSTUP_TOOLCHAIN = $rustAntes }
$motor = Join-Path $build "motor\$tipo"
Compilar $baker 'baker' @() ''
Compilar "$fuente\tools\scarlett-gut" 'gut' @() ''

$gut = "$build\gut\release\scarlett-gut.exe"; $manifiestos = "$fuente\tools\scarlett-gut\manifests"
$recomp = "$fuente\crates\larp-recomp\manifests"
$json = 'cut10_runtime_entry_detours', 'cut10c_calls', 'cut10c_fixed', 'm6_2_readbacks_detours', 'sga_157_detours' | ForEach-Object { "$manifiestos\$_.json" }
$json += 'm6_1_ring_rmw_detours', 'm6_1b_escaped_rmw_detours' | ForEach-Object { "$recomp\$_.json" }

# La HAL sale del mismo plan de parches que aplica el conversor.
$plan = "$build\plan.json"
$manifiestosPlan = Join-Path $build 'manifiestos'
New-Item -ItemType Directory -Force $manifiestosPlan | Out-Null
Copy-Item $json $manifiestosPlan -Force
Push-Location $manifiestosPlan
try {
    & $gut patch $titulo "$build\plan.exe" --tls-mode keep-index0 --plan-out $plan --detours sga_157_detours.json --entry-shim --bake-subrender-arrays `
        --byte-patches cut10c_fixed.json --rehost-http --rehost-bink --extra-detours cut10_runtime_entry_detours.json --extra-detours m6_1_ring_rmw_detours.json `
        --extra-detours m6_1b_escaped_rmw_detours.json --extra-detours m6_2_readbacks_detours.json --call-redirects cut10c_calls.json | Out-Null
} finally { Pop-Location }
Remove-Item "$build\plan.exe"
$env:NVI_EXTRA_PLAN = $plan
Compilar "$fuente\tools\larp-hal" 'hal' @('--features', 'full-sga157') ''
$env:NVI_EXTRA_PLAN = $null
$hal = "$build\hal\release\larp_hal.dll"
$env:HNTR_HAL_SHA = (Get-FileHash $hal -Algorithm SHA256).Hash.ToLower()
Compilar "$fuente\tools\larp-convert" 'convert' @() ''
$env:HNTR_HAL_SHA = $null

Push-Location "$fuente\launcher-hntr"
try { pnpm install --frozen-lockfile; pnpm build } finally { Pop-Location }
Compilar "$fuente\launcher-hntr\src-tauri" 'lanzador' @() ''

# En su propia carpeta: ni comparte archivos con DirectX 12 ni los pisa.
$vulkan = Join-Path $build 'vulkan-listo'
if (-not $SinVulkan) {
    & "$PSScriptRoot\compilar-vulkan.ps1" -Build (Join-Path $build 'vulkan') -Salida $vulkan -Anterior (Join-Path $Destino 'vulkan') -Cpu $Cpu -Hilos $Hilos -Paquete:$([bool]$Paquete)
    Copy-Item -LiteralPath "$Destino\SDL3.dll" $vulkan -Force
}

if ($Paquete) {
    $version = (Get-Content "$fuente\launcher-hntr\package.json" -Raw | ConvertFrom-Json).version
    $hoja = Join-Path $build 'paquete\HNTR'
    if (Test-Path -LiteralPath $hoja) { Remove-Item -LiteralPath $hoja -Recurse -Force }
    New-Item -ItemType Directory -Force "$hoja\tools", "$hoja\D3D12", "$hoja\bin\fsr", $Paquete | Out-Null
    Copy-Item $hal, $gut, "$build\convert\release\larp-convert.exe", "$build\baker\release\larp-baker.exe", "$motor\larp-shader-baker.exe", "$motor\larp_runtime.dll" "$hoja\tools"
    Copy-Item $json "$hoja\tools"
    # La orden de consola del motor, para compilar los pipelines en «Preparar». Va junto a HNTR.exe: busca D3D12 a su lado.
    Copy-Item "$motor\larp.exe" "$hoja\hntr-precompile.exe"
    Copy-Item "$build\lanzador\release\HNTR.exe", "$fuente\packaging\shader_tune_table.json", "$fuente\LICENSE", "$Destino\dstorage.dll", "$Destino\dstoragecore.dll", "$Destino\SDL3.dll" $hoja
    Copy-Item "$Destino\D3D12\D3D12Core.dll", "$Destino\D3D12\LICENSE.txt" "$hoja\D3D12"
    Copy-Item "$Destino\bin\fsr\amd_fidelityfx_*_dx12.dll" "$hoja\bin\fsr"
    Copy-Item (Join-Path (Split-Path $PSScriptRoot) 'packaging\licencias') $hoja -Recurse
    if (-not $SinVulkan) { Copy-Item -LiteralPath $vulkan "$hoja\vulkan" -Recurse }
    # Recetas de pipelines sin shaders (`hntr-precompile.exe precompile --export-recipes`), para instalaciones nuevas.
    if ($Recetas) { Copy-Item -LiteralPath $Recetas "$hoja\seed-pipelines" -Recurse }
    # Ni el juego ni datos de este equipo.
    $malo = Get-ChildItem $hoja -Recurse -File | Where-Object { $_.Name -in 'larp.exe', 'larp-game-dir.txt', 'lmb.toml', 'created-shaders.bin' -or $_.Name -like '*scarlett_master*' -or $_.Length -eq (Get-Item -LiteralPath $titulo).Length }
    if ($malo) { throw "El paquete lleva archivos que no se pueden publicar: $($malo.Name -join ', ')" }
    $nombre = [regex]::Escape((Split-Path $env:USERPROFILE -Leaf))
    foreach ($a in Get-ChildItem $hoja -Recurse -File) {
        $bytes = [IO.File]::ReadAllBytes($a.FullName)
        foreach ($texto in [Text.Encoding]::Latin1.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes)) {
            if ($texto -match "(?i)users[\\/]+$nombre") { throw "$($a.Name) contiene una ruta de este equipo" }
        }
    }
    $zip = Join-Path (Resolve-Path $Paquete).Path "HNTR-$version-windows-x64.zip"
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
    Compress-Archive -Path $hoja -DestinationPath $zip -CompressionLevel Optimal
    if (-not $Conservar) { Remove-Item -LiteralPath $build -Recurse -Force }
    Get-FileHash $zip | ForEach-Object { "Paquete: $($_.Path)`nSHA-256: $($_.Hash)" }
    return
}

# Se guarda lo que se va a cambiar: si algo falla, vuelve la versión anterior.
$copia = Join-Path $build 'anterior'
$precompilador = Join-Path $Destino 'hntr-precompile.exe'
$habiaPrecompilador = Test-Path -LiteralPath $precompilador
if (Test-Path -LiteralPath $copia) { Remove-Item -LiteralPath $copia -Recurse -Force }
New-Item -ItemType Directory -Force "$copia\raiz", "$copia\cache" | Out-Null
Copy-Item -LiteralPath $tools "$copia\tools" -Recurse -Force
Get-ChildItem -LiteralPath $Destino -File | Copy-Item -Destination "$copia\raiz" -Force
$shaders = Join-Path $Destino 'cache\baked\shaders'
if (Test-Path -LiteralPath $shaders) { Copy-Item -LiteralPath $shaders "$copia\cache\shaders" -Recurse -Force }
try {
Copy-Item $hal, $gut, "$build\convert\release\larp-convert.exe", "$build\baker\release\larp-baker.exe", "$motor\larp-shader-baker.exe", "$motor\larp_runtime.dll" $tools -Force
Copy-Item $json $tools -Force
Copy-Item "$build\lanzador\release\HNTR.exe" $Destino -Force
Copy-Item "$motor\larp.exe" $precompilador -Force
Copy-Item "$fuente\packaging\shader_tune_table.json", "$fuente\LICENSE" $Destino -Force
if (-not $SinVulkan) {
    # Solo programa y controlador: su config.toml, partidas, shaders y FSR se quedan como están.
    $suyo = Join-Path $Destino 'vulkan'
    New-Item -ItemType Directory -Force "$copia\vulkan", "$suyo\deps" | Out-Null
    Get-ChildItem -LiteralPath $suyo -File | Copy-Item -Destination "$copia\vulkan" -Force
    if (Test-Path -LiteralPath "$suyo\deps\mesa-inst") { Move-Item -LiteralPath "$suyo\deps\mesa-inst" "$copia\vulkan\mesa-inst" }
    Get-ChildItem -LiteralPath $vulkan -File | Copy-Item -Destination $suyo -Force
    Copy-Item -LiteralPath "$vulkan\deps\mesa-inst" "$suyo\deps\mesa-inst" -Recurse
}

# Convierte el juego y prepara lo que haya cambiado. Las texturas ya hechas se conservan.
$registro = "$build\preparar.log"
$p = Start-Process "$Destino\HNTR.exe" -ArgumentList '--preparar', "`"$Juego`"" -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput $registro -RedirectStandardError "$registro.err"
Get-Content $registro, "$registro.err"
if ($p.ExitCode) { throw "La preparación falló ($($p.ExitCode))." }
} catch {
    $fallo = $_
    $sinVolver = @()
    try { Remove-Item -LiteralPath $tools -Recurse -Force; Copy-Item -LiteralPath "$copia\tools" $tools -Recurse -Force } catch { $sinVolver += 'tools' }
    foreach ($archivo in Get-ChildItem -LiteralPath "$copia\raiz" -File) {
        try { Copy-Item -LiteralPath $archivo.FullName $Destino -Force } catch { $sinVolver += $archivo.Name }
    }
    if (Test-Path -LiteralPath "$copia\vulkan") {
        try {
            Get-ChildItem -LiteralPath "$copia\vulkan" -File | Copy-Item -Destination "$Destino\vulkan" -Force
            if (Test-Path -LiteralPath "$copia\vulkan\mesa-inst") {
                if (Test-Path -LiteralPath "$Destino\vulkan\deps\mesa-inst") { Remove-Item -LiteralPath "$Destino\vulkan\deps\mesa-inst" -Recurse -Force }
                Copy-Item -LiteralPath "$copia\vulkan\mesa-inst" "$Destino\vulkan\deps\mesa-inst" -Recurse
            }
        } catch { $sinVolver += 'vulkan' }
    }
    # La copia no puede reponer lo que no existía: se quita.
    if (-not $habiaPrecompilador -and (Test-Path -LiteralPath $precompilador)) {
        try { Remove-Item -LiteralPath $precompilador -Force } catch { $sinVolver += 'hntr-precompile.exe' }
    }
    if (Test-Path -LiteralPath "$copia\cache\shaders") {
        try { Copy-Item -Path "$copia\cache\shaders\*" $shaders -Force } catch { $sinVolver += 'shaders' }
    }
    # Fuera de build, para que la próxima compilación no la borre.
    if ($sinVolver) {
        $guardada = Join-Path $Destino "copia-sin-restaurar-$(Get-Date -Format yyyyMMdd-HHmmss)"
        try { Move-Item -LiteralPath $copia $guardada; $copia = $guardada } catch { }
        throw "Falló: $fallo. No se pudo restaurar: $($sinVolver -join ', '). La copia está en $copia"
    }
    throw "Se ha restaurado la versión anterior. Falló: $fallo"
}
if (-not $Conservar) { Remove-Item -LiteralPath $build -Recurse -Force }
"HNTR instalado en $Destino"
