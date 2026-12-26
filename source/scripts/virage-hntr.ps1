<#
Ejecuta VIrage (https://github.com/VIrage-bench/VIrage, GPL-3.0-or-later) con HNTR y los
ajustes del lanzador: recorridos fijos, partida nueva cada vez, tus partidas no se tocan.
Espera a que no toques el PC antes de abrir cada pasada.
  .\virage-hntr.ps1 -Virage C:\ruta\virage-v1.0.0-win-x64 -Plan plan.json
Plan: [{"name":"actual-1","exe":"vodka.exe","track":"fast-drive","env":{}}]
Los resultados quedan en app.messhm.hntr\benchmarks\<nombre>.
#>
param([Parameter(Mandatory)][string]$Virage, [Parameter(Mandatory)][string]$Plan, [int]$Espera = 90)
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'HNTR'; $user = Join-Path $env:APPDATA 'app.messhm.hntr'
$runs = Join-Path $user 'benchmarks'; $mods = Join-Path $user 'benchmark-mods'
New-Item -ItemType Directory -Force $runs, $mods | Out-Null
Add-Type 'using System;using System.Runtime.InteropServices;public static class Quieto{[StructLayout(LayoutKind.Sequential)]public struct L{public uint s,t;}[DllImport("user32.dll")]public static extern bool GetLastInputInfo(ref L l);public static double S(){var l=new L();l.s=8;GetLastInputInfo(ref l);return unchecked((uint)Environment.TickCount-l.t)/1000.0;}}'
$cfg = Get-Content -Raw -LiteralPath "$user\launcher-config.json" -Encoding UTF8 | ConvertFrom-Json
$l = $cfg.launch; $game = Join-Path $cfg.paths.gameDir 'game_scarlett_master.exe'
$flag = { param($on) if ($on) { '1' } else { $null } }
# En una variable: PowerShell 5.1 entrega la lista entera como un solo objeto.
$steps = Get-Content -Raw -LiteralPath $Plan | ConvertFrom-Json
foreach ($c in $steps) {
    Write-Host "[$($c.name)] Empieza cuando lleves $Espera s sin tocar el raton ni el teclado. Ctrl+C para parar." -ForegroundColor Cyan
    while ([Quieto]::S() -lt $Espera) { Start-Sleep -Seconds 3 }
    if (Get-Process vodka, vodka-grabar, vodka-launcher -ErrorAction SilentlyContinue) { throw 'Hay un juego o lanzador de HNTR abierto' }
    $dir = Join-Path $runs $c.name; if (Test-Path -LiteralPath $dir) { throw "Ya existe $dir" }; New-Item -ItemType Directory $dir | Out-Null
    # Lo que deja VIrage en su carpeta si una pasada se corta.
    Get-ChildItem -LiteralPath $mods -Filter 'virage*' -Force | Remove-Item -Recurse -Force
    $e = [ordered]@{
        LARP_LOG = 'info'; NO_COLOR = '1'; LARP_GAME_DIR = $cfg.paths.gameDir; LARP_FSR_PATH = "$app\fsr"; LARP_XESS_PATH = "$app\xess"; LARP_SHADER_REPLACE = "$app\shader-replace"
        LARP_RT = 'hardware'; LARP_ULTRAWIDE = '0'; LARP_LAZY_PIPELINES = '0'; LARP_GPU_API = 'dx12'; LARP_GAME_LANGUAGE = $l.gameLanguage; LARP_MNK_BINDINGS = "$user\bindings.ini"
        LARP_MODS_DIR = $mods; LARP_MODS_DIR_ONLY = '1'; LARP_NO_MODS = $null; LARP_OWNED = $null; LLVM_PROFILE_FILE = $null
        HNTR_PROFILE = 'AMD'; LARP_THIN_ADAPTIVE_SHED = (& $flag $l.hntrAdaptive); LARP_RT_PREBUILD_MEMO = (& $flag $l.hntrMemo); LARP_PRELOAD_HNTR = (& $flag $l.hntrPreload)
        LARP_HEAP_DIRECT = (& $flag $l.hntrDirect); LARP_THIN_CAP_16T = (& $flag $l.hntrCap); LARP_SUBMIT_AHEAD = (& $flag $l.hntrAhead)
        LARP_NO_TEARING = (& $flag (!$l.allowTearing)); LARP_WEATHER_FIX = (& $flag $l.weatherFix)
        LARP_RESOLUTION = $(if ($l.resolution -ne 'default') { $l.resolution }); LARP_SUBRENDER_WORKERS = $(if ($l.subrenderWorkers) { [string]$l.subrenderWorkers })
    }
    foreach ($k in $c.env.PSObject.Properties) { $e[$k.Name] = [Environment]::ExpandEnvironmentVariables($k.Value) }
    foreach ($k in $e.Keys) { [Environment]::SetEnvironmentVariable($k, $e[$k], 'Process') }
    $exe = if ([IO.Path]::IsPathRooted($c.exe)) { $c.exe } else { Join-Path $app $c.exe }
    $track = @("$Virage\tracks\zones\$($c.track).toml", "$Virage\tracks\$($c.track).toml") | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    $arguments = @('--track', $track, '--executable', $exe, '--game', $game, '--title-settings', "$user\data\7952987A", '--runs', $dir, '--cache', "$user\cache", '--mods-dir', $mods, '--env-prefix', 'LARP_', '--startup-timeout', '900', '--idle-timeout', '600', '--arg=--console', "--arg=$($l.console)")
    Push-Location $Virage
    $ErrorActionPreference = 'Continue'
    & "$Virage\virage.exe" @arguments 2>&1 | ForEach-Object { "$_" } | Tee-Object -FilePath "$dir\virage.log"
    $code = $LASTEXITCODE; $ErrorActionPreference = 'Stop'
    Pop-Location
    foreach ($k in $c.env.PSObject.Properties) { [Environment]::SetEnvironmentVariable($k.Name, $null, 'Process') }
    Write-Host "[$($c.name)] terminado, codigo $code"
}
Write-Host 'PLAN TERMINADO' -ForegroundColor Green
