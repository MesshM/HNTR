<#
Mide HNTR en la partida guardada, con una copia de los datos. Abre el juego a pantalla
completa una vez por configuracion, unos dos minutos y medio cada una: no toques el PC.
  .\medir-hntr.ps1 -Plan plan.json
Cada entrada del plan: {"name":"...","env":{"LARP_X":"1"},"ini":{"upscaler_mode":"quality"}}
Los registros quedan junto al plan. analiza-hntr.py los resume. La partida carga en dos
escenas distintas (unos 3 800 o 7 600 dibujos): compara solo las que coincidan.
#>
param([string]$Plan, [int]$Mundo = 75)
$ErrorActionPreference = 'Continue'
$base = Split-Path (Resolve-Path -LiteralPath $Plan).Path; $user = Join-Path $env:APPDATA 'app.messhm.hntr'; $app = Join-Path $env:LOCALAPPDATA 'HNTR'
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class K {
 [StructLayout(LayoutKind.Sequential)] public struct KI { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
 [StructLayout(LayoutKind.Explicit, Size=40)] public struct IN { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KI k; }
 [DllImport("user32.dll")] public static extern uint SendInput(uint n, IN[] i, int s);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 public static void Key(ushort s, bool up) { var i = new IN[1]; i[0].type = 1; i[0].k.scan = s; i[0].k.flags = 8u | (up ? 2u : 0u); SendInput(1, i, 40); }
}
'@
function Enter-Key($p) {
    $p.Refresh(); [void][K]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep -Milliseconds 400
    $o = 0; [void][K]::GetWindowThreadProcessId([K]::GetForegroundWindow(), [ref]$o)
    if ($o -ne $p.Id) { return $false }
    [K]::Key(28, $false); Start-Sleep -Milliseconds 120; [K]::Key(28, $true); $true
}
$game = (Get-Content -Raw -LiteralPath (Join-Path $user 'launcher-config.json') | ConvertFrom-Json).paths.gameDir
$plans = Get-Content -Raw -LiteralPath $Plan | ConvertFrom-Json
foreach ($c in $plans) {
    if (Get-Process vodka, vodka-launcher -ErrorAction SilentlyContinue) { "PARADO: hay otro juego o lanzador abierto"; break }
    $data = Join-Path $base 'data'; if (Test-Path $data) { Remove-Item $data -Recurse -Force }
    Copy-Item (Join-Path $user 'data') $data -Recurse
    $ini = Join-Path $data '7952987A\settings.ini'; $text = [IO.File]::ReadAllText($ini)
    foreach ($s in $c.ini.PSObject.Properties) { $text = [regex]::Replace($text, "(?m)^$($s.Name) = .*$", "$($s.Name) = $($s.Value)") }
    [IO.File]::WriteAllText($ini, $text)
    $e = [ordered]@{ LARP_LOG='info'; NO_COLOR='1'; LARP_GAME_DIR=$game; LARP_CACHE_DIR="$user\cache"; LARP_DATA_DIR=$data
        LARP_FSR_PATH="$app\fsr"; LARP_XESS_PATH="$app\xess"; LARP_SHADER_REPLACE="$app\shader-replace"; LARP_RT='hardware'; LARP_ULTRAWIDE='0'; LARP_RESOLUTION='2560x1440'
        LARP_LAZY_PIPELINES='0'; LARP_SUBRENDER_WORKERS='8'; LARP_MNK_BINDINGS="$user\bindings.ini"; LARP_GAME_LANGUAGE='es-MX'; LARP_NO_TEARING='1'
        HNTR_PROFILE='AMD'; LARP_THIN_ADAPTIVE_SHED='1'; LARP_RT_PREBUILD_MEMO='1'; LARP_PRELOAD_HNTR='1'; LARP_HEAP_DIRECT='1'; LARP_HEAP_DIRECT_SHARDED='1'; LARP_GPU_API='dx12'
        LARP_THIN_CAP_16T=$null; LARP_SUBMIT_AHEAD=$null; LARP_CARD_TIMES=$null }
    foreach ($k in $c.env.PSObject.Properties) { $e[$k.Name] = $k.Value }
    foreach ($k in $e.Keys) { [Environment]::SetEnvironmentVariable($k, $e[$k], 'Process') }
    $log = Join-Path $base "$($c.name).log"; $exe = if ($c.exe) { $c.exe } else { "$app\vodka.exe" }
    $p = Start-Process -FilePath $exe -ArgumentList 'run "' + $game + '\game_scarlett_master.exe" --execute --console series-x -- -skipToIIS' -WorkingDirectory $app -RedirectStandardOutput "$log.out" -RedirectStandardError $log -PassThru
    foreach ($k in $c.env.PSObject.Properties) { [Environment]::SetEnvironmentVariable($k.Name, $null, 'Process') }
    $start = Get-Date; $world = $null; $keys = 0; $gpu = @(); $cpu = @(); $pos = 0
    while (!$p.HasExited -and ((Get-Date) - $start).TotalSeconds -lt 330) {
        Start-Sleep -Seconds 4
        $fs = [IO.File]::Open($log, 'Open', 'Read', 'ReadWrite'); [void]$fs.Seek($pos, 'Begin'); $r = New-Object IO.StreamReader $fs; $new = $r.ReadToEnd(); $pos = $fs.Position; $r.Close()
        $up = ((Get-Date) - $start).TotalSeconds
        $d = [regex]::Matches($new, ', (\d+) draws/frame'); $draws = if ($d.Count) { [int]$d[$d.Count - 1].Groups[1].Value } else { -1 }
        if (!$world -and $draws -ge 2500) { $world = Get-Date }
        if (!$world -and $keys -lt 4 -and $up -gt 30 + 18 * $keys) { if (Enter-Key $p) { $keys++ } }
        if ($world) {
            $s = (Get-Counter '\GPU Engine(*)\Utilization Percentage' -ErrorAction SilentlyContinue).CounterSamples | Where-Object { $_.InstanceName -like "pid_$($p.Id)_*" }
            $gpu += ($s | Measure-Object CookedValue -Maximum).Maximum
            $cpu += (Get-Counter '\Processor(_Total)\% Processor Time').CounterSamples[0].CookedValue
            if (((Get-Date) - $world).TotalSeconds -gt $Mundo) { break }
        }
    }
    if (!$p.HasExited) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(15000) }
    $g = if ($gpu) { [math]::Round(($gpu | Measure-Object -Average).Average) } else { '?' }; $k = if ($cpu) { [math]::Round(($cpu | Measure-Object -Average).Average) } else { '?' }
    "$($c.name) | GPU $g % | CPU $k % | mundo $([bool]$world)" | Tee-Object -FilePath (Join-Path $base 'resumen.txt') -Append
    Start-Sleep -Seconds 4
}
'MEDICIONES TERMINADAS' | Tee-Object -FilePath (Join-Path $base 'resumen.txt') -Append
