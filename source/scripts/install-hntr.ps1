<#
Instala HNTR como aplicación propia, separada de VODKA:
  programa   %LOCALAPPDATA%\HNTR
  datos      %APPDATA%\app.messhm.hntr   (ajustes, partidas, caché, registros)
Con -MigrarDesde pasa ahí lo que una instalación anterior guardaba en su carpeta
(Run y Private). Las partidas se copian y se comprueban archivo a archivo. La caché
se mueve. No borra nada más: al terminar dice qué queda en la carpeta antigua.
#>
param(
    [Parameter(Mandatory)][string]$Paquete,
    [string]$MigrarDesde
)
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'HNTR'
$user = Join-Path $env:APPDATA 'app.messhm.hntr'
$needed = 'vodka.exe', 'vodka-launcher.exe', 'SDL3.dll', 'D3D12\D3D12Core.dll', 'shader-replace', 'vulkan\d3d12.dll', 'vulkan\d3d12core.dll', 'vulkan\dxgi.dll'
foreach ($n in $needed) { if (!(Test-Path -LiteralPath (Join-Path $Paquete $n))) { throw "Falta $n en el paquete. No se ha cambiado nada." } }
$open = @(Get-Process -Name 'vodka', 'vodka-launcher' -ErrorAction SilentlyContinue)
if ($open) { throw "Cierra antes el juego y el lanzador (abiertos: $($open.Name -join ', ')). No se ha cambiado nada." }

function Get-Sums([string]$dir) {
    $sums = @{}
    foreach ($f in Get-ChildItem -LiteralPath $dir -Recurse -File -Force) { $sums[$f.FullName.Substring($dir.Length)] = (Get-FileHash -LiteralPath $f.FullName).Hash }
    $sums
}

New-Item -ItemType Directory -Force -Path $app, $user | Out-Null
# Programa: carpetas completas, para que no quede un shader de otra versión.
foreach ($item in Get-ChildItem -LiteralPath $Paquete -Force) {
    $target = Join-Path $app $item.Name
    if ($item.PSIsContainer -and (Test-Path -LiteralPath $target)) { Remove-Item -LiteralPath $target -Recurse -Force }
    Copy-Item -LiteralPath $item.FullName -Destination $app -Recurse -Force
}
Write-Host "Programa instalado en $app"

if ($MigrarDesde) {
    $run = Join-Path $MigrarDesde 'Run'
    $private = Join-Path $MigrarDesde 'Private'
    $data = Join-Path $user 'data'
    if ((Test-Path -LiteralPath "$private\data") -and !(Test-Path -LiteralPath $data)) {
        Copy-Item -LiteralPath "$private\data" -Destination $data -Recurse -Force
        $a = Get-Sums "$private\data"; $b = Get-Sums $data
        $bad = @($a.Keys | Where-Object { $a[$_] -ne $b[$_] })
        if ($bad -or !$a.Count) { throw "La copia de las partidas no coincide ($($bad.Count) archivos). Las originales siguen en $private\data" }
        Write-Host "Partidas copiadas y comprobadas: $($a.Count) archivos"
    }
    if ((Test-Path -LiteralPath "$private\cache") -and !(Test-Path -LiteralPath "$user\cache")) {
        Move-Item -LiteralPath "$private\cache" -Destination "$user\cache"
        Write-Host 'Caché movida'
    }
    if ((Test-Path -LiteralPath "$private\bindings.ini") -and !(Test-Path -LiteralPath "$user\bindings.ini")) { Copy-Item -LiteralPath "$private\bindings.ini" -Destination $user }
    foreach ($n in 'launcher-window.json', 'playtime.json', 'logs') {
        if ((Test-Path -LiteralPath "$run\$n") -and !(Test-Path -LiteralPath "$user\$n")) { Copy-Item -LiteralPath "$run\$n" -Destination "$user\$n" -Recurse }
    }
    if ((Test-Path -LiteralPath "$run\launcher-config.json") -and !(Test-Path -LiteralPath "$user\launcher-config.json")) {
        $json = [IO.File]::ReadAllText("$run\launcher-config.json")
        foreach ($pair in @(@($run, $app), @($private, $user))) {
            $json = $json.Replace($pair[0].Replace('\', '\\'), $pair[1].Replace('\', '\\'))
        }
        $null = $json | ConvertFrom-Json
        [IO.File]::WriteAllText("$user\launcher-config.json", $json, [Text.UTF8Encoding]::new($false))
        Write-Host 'Ajustes migrados'
    }
    Write-Host "Queda en ${MigrarDesde}: $((Get-ChildItem -LiteralPath $MigrarDesde -Force).Name -join ', ')"
}

$shell = New-Object -ComObject WScript.Shell
foreach ($folder in [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop')) {
    $link = $shell.CreateShortcut((Join-Path $folder 'HNTR.lnk'))
    $link.TargetPath = Join-Path $app 'vodka-launcher.exe'
    $link.WorkingDirectory = $app
    $link.IconLocation = "$($link.TargetPath),0"
    $link.Save()
}
Write-Host 'Accesos directos creados en el escritorio y en Inicio'
Write-Host 'LISTO'
