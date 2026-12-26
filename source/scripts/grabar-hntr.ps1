<#
Graba como se usa el motor mientras juegas, para compilar HNTR a medida (PGO).
Usa vodka-grabar.exe, compilado con -Cprofile-generate y la caracteristica pgo-flush, y
una COPIA de tus partidas: lo que avances aqui no se guarda en las tuyas.
#>
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'HNTR'
$user = Join-Path $env:APPDATA 'app.messhm.hntr'
$out = Join-Path $user 'grabacion'
$exe = Join-Path $app 'vodka-grabar.exe'
if (!(Test-Path -LiteralPath $exe)) { throw "Falta $exe" }
if (Get-Process vodka, vodka-grabar, vodka-launcher -ErrorAction SilentlyContinue) { Write-Host 'Cierra antes el juego y el lanzador de HNTR.' -ForegroundColor Yellow; return }
$cfg = Get-Content -Raw -LiteralPath (Join-Path $user 'launcher-config.json') -Encoding UTF8 | ConvertFrom-Json
$l = $cfg.launch; $game = $cfg.paths.gameDir
New-Item -ItemType Directory -Force -Path $out | Out-Null
$data = Join-Path $out 'data'
if (Test-Path -LiteralPath $data) { Remove-Item -LiteralPath $data -Recurse -Force }
Copy-Item -LiteralPath (Join-Path $user 'data') -Destination $data -Recurse
$owned = @(); if ($l.ultimateEdition) { $owned += '9PN4LLBR8RCH' }; if ($l.viceCityPack) { $owned += '9PLVSSH8849X' }
$flag = { param($on) if ($on) { '1' } else { $null } }
$e = [ordered]@{
    # Sin %m: activa la fusion y cada guardado de pgo-flush volveria a sumar los anteriores.
    LLVM_PROFILE_FILE = (Join-Path $out 'hntr-%p.profraw')
    LARP_LOG = 'info'; NO_COLOR = '1'; LARP_GAME_DIR = $game; LARP_CACHE_DIR = (Join-Path $user 'cache'); LARP_DATA_DIR = $data
    LARP_FSR_PATH = "$app\fsr"; LARP_XESS_PATH = "$app\xess"; LARP_SHADER_REPLACE = "$app\shader-replace"
    LARP_RT = 'hardware'; LARP_ULTRAWIDE = '0'; LARP_LAZY_PIPELINES = '0'; LARP_GPU_API = 'dx12'
    LARP_MNK_BINDINGS = (Join-Path $user 'bindings.ini'); LARP_GAME_LANGUAGE = $l.gameLanguage; LARP_OWNED = ($owned -join ',')
    HNTR_PROFILE = 'AMD'; LARP_THIN_ADAPTIVE_SHED = (& $flag $l.hntrAdaptive); LARP_RT_PREBUILD_MEMO = (& $flag $l.hntrMemo)
    LARP_PRELOAD_HNTR = (& $flag $l.hntrPreload); LARP_HEAP_DIRECT = (& $flag $l.hntrDirect); LARP_THIN_CAP_16T = (& $flag $l.hntrCap); LARP_SUBMIT_AHEAD = (& $flag $l.hntrAhead)
    LARP_WEATHER_FIX = (& $flag $l.weatherFix); LARP_NO_TEARING = (& $flag (!$l.allowTearing))
}
if ($l.resolution -ne 'default') { $e.LARP_RESOLUTION = $l.resolution }
if ($l.subrenderWorkers) { $e.LARP_SUBRENDER_WORKERS = [string]$l.subrenderWorkers }
foreach ($k in $e.Keys) { [Environment]::SetEnvironmentVariable($k, $e[$k], 'Process') }
Write-Host 'Grabando. Ira mas lento de lo normal: es lo esperado.'
Write-Host 'Entra en la partida y juega unos 10 minutos: conduce rapido por la ciudad, por zonas con mucho trafico, y camina un poco.'
Write-Host 'Al terminar, espera 30 segundos quieto y cierra la ventana del juego.'
$p = Start-Process -FilePath $exe -ArgumentList ('run "' + $game + '\game_scarlett_master.exe" --execute --console ' + $l.console) -WorkingDirectory $app -RedirectStandardError "$out\grabar.log" -RedirectStandardOutput "$out\grabar.out" -PassThru
$p.WaitForExit()
$raw = @(Get-ChildItem -LiteralPath $out -Filter *.profraw | Where-Object Length -gt 0)
if ($raw) { Write-Host "GRABACION LISTA: $([math]::Round(($raw | Measure-Object Length -Sum).Sum / 1MB)) MB. Ya puedes avisar a Claude." -ForegroundColor Green }
else { Write-Host 'No se ha grabado nada. Avisa a Claude: el registro esta en grabacion\grabar.log' -ForegroundColor Red }
Remove-Item -LiteralPath $data -Recurse -Force
