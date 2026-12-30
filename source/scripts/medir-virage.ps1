#requires -Version 7
<#
.SYNOPSIS
Mide HNTR con VIrage: una o varias pasadas, con datos, ajustes y partidas aparte.

.DESCRIPTION
Cada pasada usa una copia de lmb.toml (no se toca la instalación), parte de "todo lo opcional apagado,
FSR Calidad, generación x2" y aplica encima las claves pedidas de [graphics].
Antes de cada pasada espera a que no quede ningún proceso de -WaitFor lanzado con "exec" o "-p",
a que HNTR y el juego estén cerrados y, si se pide -IdleMinutes, a que nadie toque teclado ni ratón ese tiempo.
Una pasada que no sea válida se repite -Retries veces.

.EXAMPLE
./medir-virage.ps1 -HntrDir C:\Games\HNTR -Virage D:\virage\virage.exe -OutDir D:\bench -Pasadas @(
    'base-1|virage-reference|', 'al-1|D:\bench\tracks\hntr-corta.toml|anti_lag_2=true')

Cada pasada es 'nombre|recorrido|clave=valor;clave=valor'. Las claves sueltas van a [graphics]; con prefijo,
"ui." a [ui], "diag." a [diag], "raw." a [raw_block], y "env.LARP_X=1" pone esa variable de entorno solo en esa pasada.
#>
param(
    [Parameter(Mandatory)][string]$HntrDir,
    [Parameter(Mandatory)][string]$Virage,
    [Parameter(Mandatory)][string]$OutDir,
    [Parameter(Mandatory)][string[]]$Pasadas,
    [string]$TitleData,
    [int]$IdleMinutes = 0,
    [int]$MaxWaitMinutes = 120,
    [string[]]$WaitFor = @(),
    [int]$Retries = 1
)
$ErrorActionPreference = 'Stop'
$inv = [Globalization.CultureInfo]::InvariantCulture

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Equipo {
    [StructLayout(LayoutKind.Sequential)] struct LII { public uint size; public uint time; }
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LII i);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
    [DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f);
    public static uint LastInput() { var l = new LII { size = 8 }; GetLastInputInfo(ref l); return l.time; }
    public static double IdleSeconds() { return unchecked((uint)Environment.TickCount - LastInput()) / 1000.0; }
}
'@

$HntrDir = (Resolve-Path $HntrDir).Path
$Virage = (Resolve-Path $Virage).Path
New-Item -ItemType Directory -Force "$OutDir\pasadas" | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
if (-not $TitleData) { $TitleData = (Get-ChildItem "$HntrDir\data" -Directory | Select-Object -First 1).FullName }
$gameDir = (Get-Content "$HntrDir\larp-game-dir.txt" -Raw).Trim()
$waited = [Diagnostics.Stopwatch]::new()

function Log($m) { $line = '{0:HH:mm:ss} {1}' -f (Get-Date), $m; Add-Content "$OutDir\medir.log" $line; $line | Write-Host }

function Get-Busy {
    $why = @()
    foreach ($n in $WaitFor) {
        $p = @(Get-CimInstance Win32_Process -Filter "Name='$n.exe'" | Where-Object { $_.CommandLine -match '(^|\s)(exec|-p)(\s|$)' })
        if ($p.Count) { $why += "$n x$($p.Count)" }
    }
    if (Get-Process larp, HNTR -ErrorAction SilentlyContinue) { $why += 'HNTR o el juego abiertos' }
    if ([Equipo]::IdleSeconds() -lt $IdleMinutes * 60) { $why += 'equipo en uso' }
    $why -join ', '
}

function Wait-Free {
    $said = ''
    $waited.Start()
    while ($why = Get-Busy) {
        if ($waited.Elapsed.TotalMinutes -ge $MaxWaitMinutes) { $waited.Stop(); Log "sin hueco tras $MaxWaitMinutes min ($why)"; return $false }
        $kind = $why -replace ' x\d+', ''
        if ($kind -ne $said) { Log "esperando: $why"; $said = $kind }
        Start-Sleep -Seconds 15
    }
    $waited.Stop()
    $true
}

function Set-Section([string]$toml, [Collections.IDictionary]$keys, [string]$section) {
    if (-not $keys.Count) { return $toml }
    if ($toml -notmatch "(?m)^$([regex]::Escape($section))[ \t]*\r?$") { $toml = $toml.TrimEnd() + "`n`n$section`n" }
    foreach ($k in $keys.Keys) {
        $v = $keys[$k]
        if ($v -notmatch '^(true|false|\d+(\.\d+)?)$') { $v = "`"$v`"" }
        if ($toml -match "(?m)^$k\s*=") { $toml = $toml -replace "(?m)^$k\s*=[^\r\n]*", "$k = $v" }
        else { $toml = $toml -replace "(?m)^$([regex]::Escape($section))[ \t]*", "$section`n$k = $v" }
    }
    $toml
}

function Get-Stats([double[]]$dt) {
    $s = [double[]]$dt.Clone(); [Array]::Sort($s)
    $n = $s.Length
    $slow = [int][Math]::Ceiling($n * 0.01)
    $sum = 0.0; foreach ($x in $s) { $sum += $x }
    $tail = 0.0; for ($i = $n - $slow; $i -lt $n; $i++) { $tail += $s[$i] }
    [ordered]@{
        frames     = $n
        avg_fps    = [Math]::Round($n * 1000 / $sum, 2)
        low1_fps   = [Math]::Round($slow * 1000 / $tail, 2)
        p99_ms     = [Math]::Round($s[[int][Math]::Round(($n - 1) * 0.99, [MidpointRounding]::AwayFromZero)], 2)
        p999_ms    = [Math]::Round($s[[int][Math]::Round(($n - 1) * 0.999, [MidpointRounding]::AwayFromZero)], 2)
        over35_pct = [Math]::Round(100 * @($s | Where-Object { $_ -gt 28.57 }).Count / $n, 1)
        worst_ms   = [Math]::Round($s[$n - 1], 2)
    }
}

# Uso de la gráfica y del procesador por el juego en el 10 % de segundos más lentos: dice quién frena.
function Get-SlowLoad([object]$background, [double[][]]$frames) {
    $c = @($background.columns); $g = $c.IndexOf('gpu_game_pct'); $p = $c.IndexOf('cpu_game_pct')
    if ($g -lt 0 -or $p -lt 0) { return $null }
    $bySecond = @{}
    foreach ($f in $frames) {
        $k = [int][Math]::Ceiling($f[0] / 1000)
        if (-not $bySecond.ContainsKey($k)) { $bySecond[$k] = [Collections.Generic.List[double]]::new() }
        $bySecond[$k].Add($f[1])
    }
    $points = foreach ($x in $background.series) {
        $k = [int][Math]::Round($x[0])
        if ($bySecond.ContainsKey($k)) { [pscustomobject]@{ ms = ($bySecond[$k] | Measure-Object -Average).Average; gpu = $x[$g]; cpu = $x[$p] } }
    }
    $slow = @($points | Sort-Object ms -Descending | Select-Object -First ([Math]::Max(1, [int][Math]::Ceiling(@($points).Count / 10))))
    [ordered]@{
        ms      = [Math]::Round(($slow.ms | Measure-Object -Average).Average, 1)
        gpu_pct = [Math]::Round(($slow.gpu | Measure-Object -Average).Average, 0)
        cpu_pct = [Math]::Round(($slow.cpu | Measure-Object -Average).Average, 0)
    }
}

function Invoke-Pass([string]$name, [string]$track, [Collections.IDictionary]$keys) {
    $d = "$OutDir\pasadas\$name"
    # Si la pasada ya terminó y solo faltó analizarla, no se vuelve a ejecutar.
    $done = (Test-Path "$d\virage.log") -and (Select-String -LiteralPath "$d\virage.log" -Pattern '^complete: ' -Quiet)
    if ((Test-Path $d) -and -not $done) { Move-Item $d "$d-cortada-$(Get-Date -Format HHmmss)" }
    New-Item -ItemType Directory -Force "$d\runs" | Out-Null

    $graphics = [ordered]@{ anti_lag_2 = 'false'; ray_regeneration = 'false'; upscaler_mode = 'quality'; fg_multiplier = '2x' }
    $raw = [ordered]@{}; $ui = [ordered]@{}; $diag = [ordered]@{}; $vars = [ordered]@{}
    foreach ($k in $keys.Keys) {
        switch -Wildcard ($k) {
            'raw.*' { $raw[$k.Substring(4)] = $keys[$k]; break }
            'ui.*' { $ui[$k.Substring(3)] = $keys[$k]; break }
            'diag.*' { $diag[$k.Substring(5)] = $keys[$k]; break }
            'env.*' { $vars[$k.Substring(4)] = $keys[$k]; break }
            default { $graphics[$k] = $keys[$k] }
        }
    }
    if (-not $done) {
    $toml = Set-Section (Get-Content "$HntrDir\lmb.toml" -Raw) $graphics '[graphics]'
    $toml = Set-Section $toml $ui '[ui]'
    $toml = Set-Section $toml $diag '[diag]'
    Set-Section $toml $raw '[raw_block]' | Set-Content "$d\lmb.toml" -NoNewline

    # Nada heredado: solo las variables que pone el lanzador.
    Get-ChildItem Env:LARP_* | Remove-Item
    $env:LARP_CONFIG = "$d\lmb.toml"
    $env:LARP_GAME_DIR = $gameDir
    $env:LARP_CACHE_DIR = "$HntrDir\cache\baked"
    $env:LARP_DATA_DIR = "$d\data"
    $env:LARP_SHADER_PACK_ONLY = '0'
    $env:LARP_FSR_PATH = "$HntrDir\bin\fsr"
    $env:LARP_XESS_PATH = "$HntrDir\bin\xess"
    $env:LARP_TTPF_PACKS = "$HntrDir\packs"
    $env:LARP_TTPF_PACKS_SEAL = 'preflight'
    $env:LARP_PC_DSTORAGE = '1'
    $env:LARP_PROGRESS_FILE = "$d\prewarm-progress.json"
    foreach ($k in $vars.Keys) { Set-Item "Env:$k" $vars[$k] }

    # Cada segundo: ventana activa y última entrada del usuario, con el mismo reloj que VIrage (QPC).
    $monitor = Start-ThreadJob -ArgumentList "$d\monitor.csv" -ScriptBlock {
        param($file)
        'qpc_ns,foreground,last_input' | Set-Content $file
        while (-not (Test-Path "$file.stop")) {
            $id = [uint32]0; [void][Equipo]::GetWindowThreadProcessId([Equipo]::GetForegroundWindow(), [ref]$id)
            $ns = [long]([Diagnostics.Stopwatch]::GetTimestamp() * (1e9 / [Diagnostics.Stopwatch]::Frequency))
            "$ns,$((Get-Process -Id $id -ErrorAction SilentlyContinue).ProcessName),$([Equipo]::LastInput())" | Add-Content $file
            Start-Sleep -Milliseconds 1000
        }
    }
    # Que no se apague la pantalla ni se suspenda mientras se mide.
    [void][Equipo]::SetThreadExecutionState([uint32]2147483651)
    $start = Get-Date
    Push-Location $HntrDir
    try {
        & $Virage --track $track --executable "$HntrDir\larp.exe" --game "$gameDir\game_scarlett_master.exe" `
            --title-settings $TitleData --cache "$HntrDir\cache\baked" --runs "$d\runs" --env-prefix LARP_ `
            --mods-dir "$HntrDir\mods" --no-inject --max-background-cpu 60 --max-background-gpu 60 --idle-timeout 120 *>&1 |
            Set-Content "$d\virage.log"
    } finally {
        Pop-Location
        # Se para solo: Stop-Job sobre este trabajo puede cerrar PowerShell entero.
        New-Item -ItemType File "$d\monitor.csv.stop" -Force | Out-Null
        $null = Wait-Job $monitor -Timeout 15; Remove-Job $monitor -Force
        [void][Equipo]::SetThreadExecutionState([uint32]2147483648)
        Get-ChildItem Env:LARP_* | Remove-Item
    }
    $startupLog = "$HntrDir\larp-startup.log"
    if ((Test-Path $startupLog) -and (Get-Item $startupLog).LastWriteTime -gt $start) { Copy-Item $startupLog $d }
    }

    $bad = [Collections.Generic.List[string]]::new(); $avisos = [Collections.Generic.List[string]]::new()
    $zones = @(); $all = [Collections.Generic.List[double]]::new()
    $runFile = Get-ChildItem "$d\runs" -Recurse -Filter run.json -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $runFile) { $bad.Add('VIrage no dejó run.json') }
    else {
        $root = $runFile.DirectoryName
        $run = Get-Content $runFile -Raw | ConvertFrom-Json
        if ($run.status -ne 'complete') { $bad.Add("run.json: $($run.status)") }
        $mon = @(Import-Csv "$d\monitor.csv")
        foreach ($p in $run.passes) {
            $zone = if ($p.part) { $p.part } else { $p.name }
            if (-not $p.document -or -not (Test-Path "$root\$($p.document)")) { $bad.Add("$zone sin resultado"); continue }
            $r = Get-Content "$root\$($p.document)" -Raw | ConvertFrom-Json
            if (-not $r.valid) { $bad.Add("$zone no VALID: $($r.invalid_reason)") }
            if ($r.background.system_cleanliness -ne 'CLEAN') { $bad.Add("$zone fondo $($r.background.system_cleanliness)") }
            if ($r.suspected_cold_cache) { $bad.Add("$zone caché fría") }
            $window = @($mon | Where-Object { [long]$_.qpc_ns -ge $p.capture_start_qpc_ns -and [long]$_.qpc_ns -lt $p.capture_end_qpc_ns })
            if (-not $window.Count) { $bad.Add("$zone sin muestras de foco") }
            elseif (@($window | Where-Object foreground -NE 'larp').Count) { $bad.Add("$zone juego sin foco") }
            if (@($window.last_input | Select-Object -Unique).Count -gt 1) { $avisos.Add("$zone entrada de teclado o ratón") }  # solo se anota: mover el ratón no es usar el equipo

            $csv = (Split-Path "$root\$($p.document)") + '\run_01.csv'
            # Por cuadro: ms desde el inicio, ms del cuadro y posición de la cámara.
            $rows = [double[][]]@(Get-Content $csv | Where-Object { $_ -match '^\d' } | ForEach-Object {
                    $f = $_.Split(','); , [double[]]@(foreach ($i in 1, 2, 4, 5, 6) { [double]::Parse($f[$i], $inv) }) })
            $dt = [double[]]@(foreach ($f in $rows) { $f[1] })
            $all.AddRange($dt)
            $stats = Get-Stats $dt
            $worst = @($rows | Sort-Object { $_[1] } -Descending | Select-Object -First 10 | ForEach-Object {
                    [ordered]@{ s = [Math]::Round($_[0] / 1000, 1); ms = [Math]::Round($_[1], 1); x = [Math]::Round($_[2]); y = [Math]::Round($_[3]); z = [Math]::Round($_[4]) } })
            $zones += [ordered]@{
                zone          = $zone
                frames        = $r.frames
                duration_s    = $r.duration_s
                avg_fps       = $r.avg_fps
                low1_fps      = $r.low_1pct_avg_fps
                p99_ms        = $r.p99_ms
                p999_ms       = $stats.p999_ms
                worst_ms      = $r.worst_ms
                over35_pct    = $stats.over35_pct
                slow_seconds  = Get-SlowLoad $r.background $rows
                worst_frames  = $worst
                presented_fps = if ($r.frame_generation.presented_frames) { [Math]::Round($r.frame_generation.presented_frames / $r.duration_s, 2) } else { $null }
                fg_ratio      = $r.frame_generation.ratio
                vram_peak_mb  = $r.vram_peak_mb
                render        = $r.settings.end.applied.render -join 'x'
                output        = $r.settings.end.applied.output -join 'x'
                port          = $r.port_settings.settings
                hitches_50ms  = $r.hitches_50ms
            }
        }
    }
    if (-not (Select-String -LiteralPath "$d\virage.log" -Pattern '^complete: ' -Quiet)) { $bad.Add('VIrage no terminó') }

    # Comprobar en el registro que las opciones pedidas se aplicaron.
    $applied = [ordered]@{}
    if (-not (Test-Path "$d\larp-startup.log")) { $bad.Add('sin registro de HNTR') }
    else {
        $l = "$d\larp-startup.log"
        $m = Select-String -LiteralPath $l -Pattern "made for the title's frame reset.*max_render: \[(\d+), (\d+)\]" | Select-Object -Last 1
        if ($m) { $applied.upscaler_render = '{0}x{1}' -f $m.Matches[0].Groups[1].Value, $m.Matches[0].Groups[2].Value }
        else { $bad.Add('el registro no dice la resolución del escalador') }
        $applied.anti_lag_on = [bool](Select-String -LiteralPath $l -SimpleMatch 'Anti-Lag 2 on' -Quiet)
        $applied.ray_regeneration_on = [bool](Select-String -LiteralPath $l -SimpleMatch "AMD's denoiser has the opaque reflections" -Quiet)
        if ($applied.anti_lag_on -ne ($graphics.anti_lag_2 -eq 'true')) { $bad.Add('Anti-Lag 2 no quedó como se pidió') }
        if ($applied.ray_regeneration_on -ne ($graphics.ray_regeneration -eq 'true')) { $bad.Add('Ray Regeneration no quedó como se pidió') }
        foreach ($pattern in 'device removed', 'DXGI_ERROR', 'panicked') {
            if (Select-String -LiteralPath $l -SimpleMatch $pattern -Quiet) { $bad.Add("registro: $pattern") }
        }
    }
    foreach ($z in $zones) {
        if ($z.port.LARP_UPSCALER_SCALE -ne $graphics.upscaler_mode) { $bad.Add("$($z.zone): escalador en $($z.port.LARP_UPSCALER_SCALE)"); break }
    }
    foreach ($z in $zones) {
        $generating = $z.fg_ratio -ge 1.5
        if ($generating -ne ($graphics.fg_multiplier -ne 'off')) { $bad.Add("$($z.zone): generación de cuadros medida $($z.fg_ratio)"); break }
    }
    foreach ($z in $zones) { $z.Remove('port') }

    $result = [ordered]@{
        name     = $name
        track    = [IO.Path]::GetFileNameWithoutExtension($track)
        graphics = $graphics
        ui = $ui; diag = $diag; raw_block = $raw; variables = $vars
        valid    = $bad.Count -eq 0
        reasons  = @($bad)
        avisos   = @($avisos)
        applied  = $applied
        zones    = $zones
        total    = if ($all.Count) { Get-Stats $all.ToArray() } else { $null }
        finished = (Get-Date).ToString('s')
    }
    $result | ConvertTo-Json -Depth 6 | Set-Content "$d\resultado.json"
    $result
}

foreach ($item in $Pasadas) {
    $name, $track, $set = $item -split '\|'
    $keys = [ordered]@{}
    foreach ($kv in @($set -split ';' | Where-Object { $_ })) { $k, $v = $kv -split '=', 2; $keys[$k] = $v }
    for ($try = 0; $try -le $Retries; $try++) {
        $n = if ($try) { "$name-r$($try + 1)" } else { $name }
        if (Test-Path "$OutDir\pasadas\$n\resultado.json") {
            if ((Get-Content "$OutDir\pasadas\$n\resultado.json" -Raw | ConvertFrom-Json).valid) { break } else { continue }
        }
        if (-not (Wait-Free)) { Log 'fin: no hubo hueco'; return }
        Log "empieza $n ($track $set)"
        $r = Invoke-Pass $n $track $keys
        if ($r.valid) { Log "válida $n : $($r.total.avg_fps) FPS"; break }
        Log "NO válida $n : $($r.reasons -join '; ')"
        if (Get-Process larp -ErrorAction SilentlyContinue) { Log 'fin: el juego sigue abierto'; return }
    }
}
Log 'fin'
