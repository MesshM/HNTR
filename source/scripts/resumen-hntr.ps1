param([string]$Log = (Join-Path $env:APPDATA 'app.messhm.hntr\logs\launcher.log'), [int]$MinDraws = 4000)
$ErrorActionPreference = 'Stop'
if (!(Test-Path -LiteralPath $Log)) { Write-Host 'Aun no hay registros de HNTR.'; return }
function Read-Metric([string]$value) { [double]::Parse($value,[Globalization.CultureInfo]::InvariantCulture) }
function Get-MedianValue($values) {
    $items = @($values | Sort-Object)
    $i = [int][math]::Floor($items.Count/2)
    if ($items.Count % 2) { return $items[$i] }
    return ($items[$i-1]+$items[$i])/2
}
$rows = [Collections.Generic.List[object]]::new()
$session = 0
$profile = 'Sin identificar'
$cache = '-'
$heap = $false
$history = $false
$times = $null
foreach ($line in [IO.File]::ReadLines((Resolve-Path -LiteralPath $Log).Path)) {
    if ($line -match 'vodka: vodka build') {
        $session++
        $profile = if ($line -match 'hntr=(?:Some\()?"([A-Z0-9]+)"') {$Matches[1]} else {'Sin identificar'}
        $cache = '-'
        $heap = $false
        $history = $false
        $times = $null
    } elseif ($line -match 'startup cache reuse .*shader_hits=(\d+) shader_misses=(\d+)') {
        $cache = "$($Matches[1])/$($Matches[2])"
    } elseif ($line.Contains('the fed graphics heap in card memory the CPU maps')) { $heap = $true }
    elseif ($line.Contains('HNTR: eager pipeline schedule')) { $history = $true }
    elseif ($line -match 'host: times between presents over (\d+) frames: .*median ([\d.]+), 95th percentile ([\d.]+), 99th ([\d.]+), longest ([\d.]+);') {
        $times = $Matches.Clone()
    } elseif ($line -match 'host: ([\d.]+) fps, .*?, (\d+) draws/frame;') {
        if ($times -and [int]$Matches[2] -ge $MinDraws) {
            $rows.Add([pscustomobject]@{Sesion=$session;Perfil=$profile;FPS=(Read-Metric $Matches[1]);P95=(Read-Metric $times[3]);P99=(Read-Metric $times[4]);Pico=(Read-Metric $times[5]);Cuadros=[int]$times[1];Cache=$cache;Directa=$heap;Historial=$history})
        }
        $times=$null
    }
}
if (!$rows.Count) { Write-Host "Sin intervalos completos con al menos $MinDraws draws/frame."; return }
Write-Host "Medianas por intervalo. FPS base, tiempos en ms. Filtro >= $MinDraws draws/frame."
Write-Host "Cache = aciertos/fallos. Directa e Historial indican activacion observada en el registro."
$rows | Group-Object Sesion | ForEach-Object {
    $g=$_.Group
    $last=$g[-1]
    [pscustomobject]@{Sesion=$_.Name;Perfil=$last.Perfil;Ventanas=$g.Count;Cuadros=($g|Measure-Object Cuadros -Sum).Sum;FPS=(Get-MedianValue $g.FPS);P95=(Get-MedianValue $g.P95);P99=(Get-MedianValue $g.P99);Pico=($g|Measure-Object Pico -Maximum).Maximum;Cache=$last.Cache;Directa=$last.Directa;Historial=$last.Historial}
} | Format-Table -Property Sesion,Perfil,Ventanas,Cuadros,FPS,P95,P99,Pico,Cache,Directa,Historial -AutoSize | Out-String -Width 160 | Write-Host

