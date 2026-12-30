#requires -Version 7
<#
.SYNOPSIS
Crea los recorridos de HNTR para VIrage: «hntr-escenas» y «hntr-densa».

.DESCRIPTION
hntr-escenas: cuatro escenas cortas (costa, campo con niebla, centro de noche e interior) y una final larga
que llega en vuelo rasante, baja y cruza la ciudad a ras de calle.
hntr-densa: solo el tramo que más cuesta, a la altura y velocidad del recorrido rápido de VIrage.

Los caminos de cámara salen de las zonas de VIrage 1.0.0 (GPL-3.0-or-later), que se leen y no se modifican.
Por eso no se guardan en el repositorio: se crean en -Destino, junto a las zonas que usa medir-virage.ps1.

.EXAMPLE
./crear-recorridos.ps1 -Virage D:\virage -Destino D:\bench\tracks
#>
param(
    [Parameter(Mandatory)][string]$Virage,
    [Parameter(Mandatory)][string]$Destino
)
$ErrorActionPreference = 'Stop'
$inv = [Globalization.CultureInfo]::InvariantCulture
$zonas = Join-Path (Resolve-Path $Virage).Path 'tracks\zones'

function Read-Path([string]$file) {
    $text = Get-Content -LiteralPath $file -Raw
    $rows = foreach ($m in [regex]::Matches($text, '(?m)^\s*\[(-?[\d.]+(?:\s*,\s*-?[\d.]+){5})\]')) {
        , [double[]]($m.Groups[1].Value -split ',' | ForEach-Object { [double]::Parse($_, $inv) })
    }
    if (@($rows).Count -lt 2) { throw "$file no trae un camino de cámara" }
    , [double[][]]$rows
}

function Get-Smooth([double]$x, [double]$from, [double]$to) {
    $t = [Math]::Clamp([double](($x - $from) / ($to - $from)), 0.0, 1.0)
    $t * $t * (3 - 2 * $t)
}

# Vistazo a un lado: sube y baja suave alrededor de un metro del recorrido.
function Get-Glance([double]$x, [double]$at, [double]$half, [double]$degrees) {
    $d = [Math]::Abs($x - $at)
    if ($d -ge $half) { return 0.0 }
    $degrees * [Math]::Pow([Math]::Cos($d / $half * [Math]::PI / 2), 2)
}

# El camino por metros en vez de por segundos, con el giro sin saltos de 360 grados.
class Camino {
    [double[][]]$Filas; [double[]]$Metros; [double[]]$Giro; [int]$En = 0
    Camino([double[][]]$filas) {
        $this.Filas = $filas
        $n = $filas.Count
        $this.Metros = [double[]]::new($n); $this.Giro = [double[]]::new($n)
        $this.Giro[0] = $filas[0][5]
        for ($i = 1; $i -lt $n; $i++) {
            $a = $filas[$i - 1]; $b = $filas[$i]
            $this.Metros[$i] = $this.Metros[$i - 1] + [Math]::Sqrt([Math]::Pow($b[1] - $a[1], 2) + [Math]::Pow($b[2] - $a[2], 2) + [Math]::Pow($b[3] - $a[3], 2))
            $this.Giro[$i] = $this.Giro[$i - 1] + [Math]::IEEERemainder($b[5] - $a[5], 360)
        }
    }
    # x, y, z, giro. Los metros se piden en orden creciente.
    [double[]] Punto([double]$m) {
        while ($this.En -lt $this.Metros.Count - 2 -and $this.Metros[$this.En + 1] -lt $m) { $this.En++ }
        $i = $this.En
        $t = [Math]::Clamp([double](($m - $this.Metros[$i]) / [Math]::Max($this.Metros[$i + 1] - $this.Metros[$i], 1e-6)), 0.0, 1.0)
        $a = $this.Filas[$i]; $b = $this.Filas[$i + 1]
        return [double[]]@(($a[1] + ($b[1] - $a[1]) * $t), ($a[2] + ($b[2] - $a[2]) * $t), ($a[3] + ($b[3] - $a[3]) * $t),
            ($this.Giro[$i] + ($this.Giro[$i + 1] - $this.Giro[$i]) * $t))
    }
}

# Muestras cada 0,1 s entre dos metros. -Velocidad, -Altura, -Mirada e -Inclinacion reciben los metros recorridos.
function New-Samples([double[][]]$path, [double]$from, [double]$to, [scriptblock]$Velocidad, [scriptblock]$Altura,
    [scriptblock]$Mirada, [scriptblock]$Inclinacion, [double[]]$Marcas = @()) {
    $camino = [Camino]::new($path)
    if ($to -gt $camino.Metros[-1]) { $to = $camino.Metros[-1] }
    $lines = [Collections.Generic.List[string]]::new(); $marks = @{}
    $m = $from
    for ($k = 0; $m -le $to; $k++) {
        $p = $camino.Punto($m)
        $yaw = [Math]::IEEERemainder($p[3] + (& $Mirada $m), 360)
        $lines.Add([string]::Format($inv, '    [{0:F3}, {1:F3}, {2:F3}, {3:F3}, {4:F3}, {5:F3}],',
                ($k / 10), $p[0], $p[1], ($p[2] + (& $Altura $m)), (& $Inclinacion $m), $yaw))
        foreach ($x in $Marcas) { if (-not $marks.ContainsKey($x) -and $m -ge $x) { $marks[$x] = [Math]::Round($k / 10) } }
        $m += (& $Velocidad $m) / 10
    }
    @{ Lineas = $lines; Marcas = $marks; Segundos = ($lines.Count - 1) / 10 }
}

function Write-Zone([string]$name, [string]$text) {
    # Sin marca de orden de bytes: VIrage la rechaza.
    [IO.File]::WriteAllText("$Destino\$name.toml", ($text -replace "`r`n", "`n"), [Text.UTF8Encoding]::new($false))
}

New-Item -ItemType Directory -Force "$Destino\zones" | Out-Null
$Destino = (Resolve-Path $Destino).Path
$origen = '# Camino de cámara derivado de VIrage 1.0.0 (GPL-3.0-or-later) por crear-recorridos.ps1. No editar a mano.'

# Escenas cortas. Las rectas son las de VIrage, ya voladas en el juego; cambian la hora, el clima y la velocidad.
Write-Zone 'zones\escena-1-costa' @'
# Costa con el sol bajo: agua, reflejos y horizonte.
[route]
motion = "camera"
start = [2183.743, 1087.094, 14.36]
end = [2108.629, 796.650, 14.36]

[[passes]]
name = "amanecer"
speed_mps = 12.0
hour = 7
weather = "sunny"
'@
Write-Zone 'zones\escena-2-campo' @'
# Vegetación por la tarde; a mitad de escena entra la niebla. Sube para pasar por encima de los árboles.
[route]
motion = "camera"
start = [-3886.399, 2448.029, 31.18]
end = [-4052.852, 2198.443, 44.00]

[[passes]]
name = "niebla"
speed_mps = 10.0
hour = 17
weather = "overcast"
weather_after_half = "fog"
'@
Write-Zone 'zones\escena-3-centro' @'
# Centro de la ciudad de noche: luces, escaparates y gente.
[route]
motion = "camera"
start = [-765.245, -810.482, 15.82]
end = [-710.060, -515.601, 15.82]

[[passes]]
name = "noche"
speed_mps = 10.0
hour = 22
weather = "sunny"
'@

$casa = Read-Path "$zonas\jason-house.toml"
$filas = foreach ($r in $casa) { [string]::Format($inv, '    [{0:F3}, {1:F3}, {2:F3}, {3:F3}, {4:F3}, {5:F3}],', [object[]]$r) }
Write-Zone 'zones\escena-4-interior' @"
# Interior a mediodía: luz rebotada, cristales y espejos. Mismo paseo que VIrage.
$origen
[route]
motion = "camera"

[[passes]]
name = "mediodia"
hour = 12
weather = "sunny"

[path]
samples = [
$($filas -join "`n")
]
"@

# Final: vuelo rasante a 200 km/h, bajada y ciudad a ras de calle a 126 km/h.
# Los vistazos a los lados evitan los kilómetros 5 y 7, que son los que más cuestan y se comparan con el recorrido rápido.
$rapido = Read-Path "$zonas\fast-drive.toml"
$final = New-Samples $rapido 1000 8584 `
    -Velocidad { param($m) 55.556 + (35 - 55.556) * (Get-Smooth $m 2600 3500) } `
    -Altura { param($m) 30 - 37 * (Get-Smooth $m 2400 3500) } `
    -Mirada { param($m) (Get-Glance $m 4200 220 32) + (Get-Glance $m 6000 220 -32) + (Get-Glance $m 7850 220 28) } `
    -Inclinacion { param($m) -12 + 9 * (Get-Smooth $m 2400 3500) } `
    -Marcas 5600, 6500
Write-Zone 'zones\escena-5-ciudad' @"
# Final: vuelo rasante, bajada y ciudad a ras de calle. De día, al atardecer y de noche.
$origen
[route]
motion = "camera"

[[passes]]
name = "persecucion"
hour = 12
hour_changes = [[$($final.Marcas[5600.0]), 19], [$($final.Marcas[6500.0]), 22]]
weather = "sunny"

[path]
samples = [
$($final.Lineas -join "`n")
]
"@

$denso = New-Samples $rapido 4500 7500 -Velocidad { 41.667 } -Altura { 0 } -Mirada { 0 } -Inclinacion { -6 }
Write-Zone 'zones\tramo-denso' @"
# Kilómetros 4,5 a 7,5 del recorrido rápido, a 150 km/h y a su altura: mitad de día y mitad de noche, como el original.
$origen
[route]
motion = "camera"

[[passes]]
name = "150kmh"
hour = 12
hour_after_half = 22
weather = "sunny"

[path]
samples = [
$($denso.Lineas -join "`n")
]
"@

$escenas = 'escena-1-costa', 'escena-2-campo', 'escena-3-centro', 'escena-4-interior', 'escena-5-ciudad'
Write-Zone 'hntr-escenas' ("# Cuatro escenas cortas y un final largo por la ciudad. Creado por crear-recorridos.ps1.`n" +
    (($escenas | ForEach-Object { "`n[[include]]`ntrack = `"zones/$_`"`n" }) -join ''))
Write-Zone 'hntr-densa' "# Solo el tramo que más cuesta. Creado por crear-recorridos.ps1.`n`n[[include]]`ntrack = `"zones/tramo-denso`"`n"

[pscustomobject]@{ Recorrido = 'hntr-escenas'; Final = "$($final.Segundos) s"; Horas = "$($final.Marcas[5600.0]) s y $($final.Marcas[6500.0]) s" }
[pscustomobject]@{ Recorrido = 'hntr-densa'; Final = "$($denso.Segundos) s"; Horas = 'a la mitad' }
