# HNTR

Motor de compatibilidad y lanzador para ejecutar en **Windows 11 con Radeon** un título de Xbox Series (GDK) del que ya tengas una copia. Usa DirectX 12. Este documento describe la versión 1.1.0.

![Lanzador de HNTR](source/docs/imagenes/lanzador.jpg)

> **No incluye ningún archivo de juego.** Tienes que aportar tu propia copia legal.

## Índice

- [Novedades de la 1.1](#novedades-de-la-11)
- [Requisitos](#requisitos)
- [Uso](#uso)
- [Equipo y ajustes probados](#equipo-y-ajustes-probados)
- [Rendimiento](#rendimiento)
- [Qué está probado y qué no](#qué-está-probado-y-qué-no)
- [Funciones y estado](#funciones-y-estado)
- [Ajustes y teclas](#ajustes-y-teclas)
- [Dónde se guarda cada cosa](#dónde-se-guarda-cada-cosa)
- [Defectos conocidos](#defectos-conocidos)
- [Problemas frecuentes](#problemas-frecuentes)
- [Preguntas](#preguntas)
- [Compilar](#compilar)
- [Organización del código](#organización-del-código)
- [Créditos y licencia](#créditos-y-licencia)

## Novedades de la 1.1

- **Estabilidad.** Protecciones contra cierres conocidos del juego: al arrancar, en zonas llenas, tras pausas largas y en algunas misiones. Vienen de Suspect y de los proyectos que este cita.
- **Partidas.** El guardado espera si otro programa tiene abierta la carpeta, y las copias no incluyen guardados a medio escribir. Antes de jugar con mods se hace una copia obligatoria.
- **Luz.** Corrige una carrera entre hilos que podía dar bloques o luz errónea, y unos cuadros oscuros al sol.
- **Anti-Lag 2** (apagado de fábrica): pensado para reducir el retraso entre el mando y la pantalla. La reducción no se ha medido.
- **FSR Ray Regeneration** (experimental, apagado): un filtro de AMD para los reflejos. Baja los FPS y tiene un fallo de imagen conocido.

La base, desde la 1.0:

- **Modo nativo:** el juego se convierte una vez y los shaders y las texturas se preparan de antemano para tu gráfica.
- **Solo AMD:** escalado y generación de cuadros con FSR; XeSS y DittoSR como escaladores alternativos.
- **Lanzador en español** con ajustes, partidas, mods y registros.
- **Contador de FPS** con F9 y ajustes dentro del juego con F10.
- **Todo en una carpeta**, sin usar AppData.

## Requisitos

| | |
|---|---|
| Sistema | Windows 11 de 64 bits, en un disco NTFS |
| Gráfica | Radeon con trazado de rayos y mesh shaders. Probado solo en una RX 9060 XT de 16 GB |
| Procesador | x86-64 con AVX2. Se compila a medida para Zen 3 y Zen 4 |
| Espacio | Unos 65 GB libres además del juego; mejor en un SSD NVMe |
| Juego | Tu copia. Las protecciones contra cierres solo actúan con la versión 1.0.2.1 de Series X |

Otras gráficas AMD podrían funcionar; no se han probado.

## Uso

1. Abre `HNTR.exe`.
2. Elige la carpeta de tu juego y pulsa **Preparar**. Se puede pausar y seguir después.
3. Pulsa **Jugar**.

Si cambias HDR, usa **Sistema → Volver a preparar** para rehacer los shaders.

## Equipo y ajustes probados

| | |
|---|---|
| Gráfica | Radeon RX 9060 XT 16 GB (RDNA 4), controlador 32.0.32031.5009 |
| Procesador | Ryzen 7 5700X (Zen 3, 8 núcleos, 16 hilos) |
| Memoria | 64 GB |
| Sistema | Windows 11 de 64 bits |
| Pantalla | 2560×1440, HDR |
| Perfil | Series X |
| Imagen | FSR en Calidad, generación de cuadros FSR ×2, sin límite de FPS |
| Efectos | Desenfoque de movimiento y viñetas desactivados |

## Rendimiento

Todos los números son **FPS reales**: no cuentan los cuadros generados.

El objetivo del proyecto son **35 FPS reales estables**. Con los datos de abajo, la media lo supera en las tres zonas, pero los momentos más lentos quedan por debajo en la ciudad y conduciendo rápido.

> **Cifras provisionales** del 27-12-2026. Cada dato de las zonas sale de **una sola pasada**: diferencias de 1 o 2 FPS no significan nada.

### Por zona (1.1.0, todo lo opcional apagado, 1 pasada)

| Zona | Media | 1 % más lento |
|---|---|---|
| Ciudad | 41,9 | 33,3 |
| Costa | 45,2 | 38,3 |
| Interior de una casa | 44,0 | 35,0 |

### Cámara a gran velocidad (2 pasadas)

Medido en una versión anterior a la 1.1.0 (`ddb6c60`), con Anti-Lag 2, `LARP_FG_REAL_AHEAD=1` y `LARP_LIGHTING_3WAY_SYNC=past46` activos a la vez.

| Recorrido | Media (cada pasada) | 1 % más lento (cada pasada) |
|---|---|---|
| 150 km/h | 38,1 y 38,1 | 27,2 y 26,5 |
| 220 km/h | 37,7 y 37,5 | 25,1 y 25,6 |

### Comparación por opción (1 pasada)

Cada celda es «media / 1 % más lento». Compara cada fila solo con la base de su misma tabla.

Versión `ddb6c60` (anterior a la 1.1.0):

| Opción | Ciudad | Costa | Casa |
|---|---|---|---|
| Base, todo apagado | 41,5 / 33,4 | 45,1 / 37,5 | 44,1 / 35,0 |
| Anti-Lag 2 | 40,9 / 34,0 | 44,6 / 37,3 | 43,2 / 34,7 |
| `LARP_FG_REAL_AHEAD=1` | 41,9 / 32,8 | 45,5 / 38,8 | 44,0 / 34,5 |
| `LARP_LIGHTING_3WAY_SYNC=past46` | 41,5 / 32,8 | 45,2 / 38,3 | 43,9 / 35,1 |

Versión 1.1.0:

| Opción | Ciudad | Costa | Casa |
|---|---|---|---|
| Base, todo lo opcional apagado | 41,9 / 33,3 | 45,2 / 38,3 | 44,0 / 35,0 |
| Ray Regeneration | 34,2 / 26,2 | 38,0 / 32,8 | 36,3 / 29,3 |
| `LARP_LIGHTING_OWN_VIEW=1` | 41,6 / 33,0 | 45,4 / 38,3 | 44,0 / 35,6 |
| `LARP_WATER_GLASS=1` | 41,8 / 33,7 | 45,5 / 38,6 | 44,1 / 35,4 |

**Modos de FSR** (Calidad, Equilibrado, Rendimiento): sin comparar. Solo se ha medido Calidad.

### Cómo se midió

- [VIrage 1.0.0](https://github.com/VIrage-bench/VIrage/releases/tag/v1.0.0): partida nueva y cámara automática por recorridos fijos, de día y de noche.
- VIrage cuenta los cuadros que entrega el motor del juego, antes de la generación.
- «1 % más lento» es la media, en FPS, del 1 % de cuadros que más tardaron.
- Datos y ajustes aparte de los del usuario.
- **No mide** conducir a mano, menús, combate, un vehículo propio ni suelo mojado.

## Qué está probado y qué no

| Probado en el juego | Sin probar |
|---|---|
| Arrancar desde el lanzador y salir (1.1.0) | Guardar y cargar en la 1.1.0, cuyo código de guardado cambió |
| Recorridos de cámara en ciudad, costa e interior | Conducir a mano, mapa, menús, F10 y Alt+Intro |
| Cargar partida, mapa y subir a vehículos (versión anterior, `ddb6c60`) | Sesión larga con las protecciones de la 1.1.0 |
| 23 minutos seguidos sin errores (`ddb6c60`) | Restaurar una copia e instalar un mod desde el lanzador |
| Encender y apagar Anti-Lag 2 y Ray Regeneration en el lanzador | Pausa larga, `LARP_SCRIPT_RATE` y el efecto de `LARP_WATER_GLASS` |
| | Cuánto reduce la latencia Anti-Lag 2 |
| | Cualquier gráfica que no sea la RX 9060 XT |

Las protecciones contra cierres no se pueden dar por comprobadas hasta que se produzca la situación que evitan.

## Funciones y estado

| Función | De fábrica | Estado |
|---|---|---|
| Modo nativo (conversión y preparación previa) | Activado | En uso |
| Escalado y generación de cuadros FSR | Se elige en el lanzador | Probado en Calidad y ×2 |
| XeSS y DittoSR como escaladores | Se eligen en el lanzador | Sin medir |
| Contador de FPS (F9) | Se elige | En uso |
| Protecciones contra cierres | Activado | Ver [estabilidad](source/docs/hntr-estabilidad.md) |
| Corrección de cuadros oscuros al sol | Activado | No tiene interruptor |
| Luz en varios hilos sincronizada (`LARP_LIGHTING_3WAY_SYNC`) | Activado (`past46`) | Probado |
| Volcado pequeño tras un cierre (`LARP_CRASH_MINIDUMP`) | Activado | Se queda en tu equipo |
| Anti-Lag 2 | Apagado | Sin errores en pruebas; latencia sin medir |
| Cuadros reales en cola (`LARP_FG_REAL_AHEAD`) | Apagado | Probado sin errores, sin mejora demostrada |
| Luz con vista propia (`LARP_LIGHTING_OWN_VIEW`) | Apagado | Sin diferencias a la vista |
| Cristal bajo el agua (`LARP_WATER_GLASS`) | Apagado | Efecto sin ver |
| Guiones a 60 FPS sin límite (`LARP_SCRIPT_RATE`) | Apagado | Sin probar |
| FSR Ray Regeneration | Apagado | **Experimental**, con fallo de imagen |
| Path tracing | No existe | En estudio |

## Ajustes y teclas

Los ajustes se cambian en la página **Ajustes** del lanzador, con el juego cerrado, o con **F10** dentro del juego. Se guardan en `lmb.toml`. Algunos solo valen desde el siguiente arranque.

| Tecla | Qué hace |
|---|---|
| F9 | Contador de FPS: apagado, simple o completo |
| F10 | Ajustes dentro del juego; libera el ratón |
| Mayús+F10 | Menú clásico |
| Alt+Intro | Ventana sin bordes |
| Alt+Tab | Libera el ratón |

La distribución de mando, teclado y ratón está en [controles](source/docs/controls-and-input.md) (documento heredado, en inglés). En HNTR los controles se leen de `lmb.toml`, no de `bindings.ini`.

Los interruptores `LARP_…` son variables de entorno. Se pueden escribir en `lmb.toml`:

```toml
[overrides]
LARP_WATER_GLASS = "1"
```

Detalle: [latencia](source/docs/hntr-latencia.md), [estabilidad](source/docs/hntr-estabilidad.md) y [FSR y Ray Regeneration](source/docs/hntr-fsr-y-ray-regeneration.md).

## Dónde se guarda cada cosa

Todo está dentro de la carpeta de HNTR. Se puede mover entera.

| Qué | Dónde |
|---|---|
| Ajustes | `lmb.toml` |
| Partidas | `data\<título>\saves` |
| Copias de partidas del lanzador | `data\<título>\save-backups` |
| Informe de cierres y volcado | `data\<título>\crashes.log`, `crash.dmp` |
| Registro de arranque | `larp-startup.log` |
| Otros registros | `logs` |
| Shaders preparados | `cache\baked` |
| Datos de la ventana del lanzador | `cache\lanzador` |
| Texturas preparadas | `packs` |
| Mods | `mods` |

`<título>` es el identificador del juego, un código de ocho caracteres.

## Defectos conocidos

- **Ray Regeneration estropea un reflejo:** en un cristal que hace de espejo, de día, la ventana reflejada sale apagada, violeta y con bordes rotos. Se repite siempre. Cuesta además entre 4 y 5,4 ms por cuadro.
- **Los momentos lentos no llegan a 35 FPS** en la ciudad (33) ni conduciendo rápido (25 a 27).
- **Tirones a gran velocidad:** en una prueba larga a 220 km/h hubo seis, de 50 a 67 ms. No se sabe si son nuevos.
- **`bindings.ini` no se aplica.**
- **El contador pasó de simple a completo** dos veces sin intención aparente. Sin confirmar si fue una pulsación de F9.
- **Una protección de guiones evita el cierre, pero no asegura que la misión termine.** Si se queda parada, carga una partida anterior.
- **No hay actualizador automático.**

## Problemas frecuentes

| Problema | Qué hacer |
|---|---|
| El botón dice **Preparar** otra vez, o la preparación quedó a medias | Púlsalo: sigue donde se quedó. Comprueba el espacio libre |
| Faltan archivos al compilar | Copia en la carpeta de destino los [componentes](#componentes-que-no-están-en-el-repositorio) que indique el mensaje |
| La imagen se ve mal después de cambiar HDR | **Sistema → Volver a preparar** |
| El juego se cierra | Mira **Sistema → Último registro**, `larp-startup.log` y `data\<título>\crashes.log` |
| Se cierra después de instalar un mod | Desactívalo en **Mods** y, si hace falta, restaura la copia en **Partidas** |
| Van pocos FPS | Apaga Ray Regeneration y prueba un modo de FSR de más rendimiento |
| Cristales negros vistos desde debajo del agua | `LARP_WATER_GLASS = "1"` |
| Ray Regeneration no hace nada | Falta su DLL en `bin\fsr` o no es la versión 1.2.x. El registro dice el motivo |

Antes de compartir `crash.dmp` o un registro, revísalo: puede contener datos de tu equipo.

## Preguntas

**¿Trae el juego?** No.

**¿Funciona en NVIDIA, Intel o Linux?** No es un objetivo y no se ha probado. HNTR es solo para AMD en Windows 11.

**¿Los FPS del contador con generación son los de las tablas?** No. Las tablas solo cuentan cuadros reales.

**¿Puedo mover la carpeta?** Sí. Los datos van con ella.

**¿Tendrá path tracing?** Está en estudio. No hay fecha ni compromiso.

**¿Y mis partidas si reinstalo?** El guion de compilación conserva partidas, ajustes, mods y texturas. Aun así, crea antes una copia en **Partidas**.

## Compilar

Necesitas Visual Studio 2022 con C++, el SDK de Windows, Rust (la versión se elige sola con `rust-toolchain.toml`), Node.js, pnpm, Git y PowerShell 7.4 o posterior. Desde `source`:

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Juego 'D:\Juegos\MiJuego'
```

Compila, instala en esa carpeta, prepara el juego y borra los archivos intermedios. Conserva tus partidas, ajustes, mods y texturas. El procesador se detecta solo; `-Cpu` lo cambia.

### Componentes que no están en el repositorio

Los necesarios deben estar ya en la carpeta de destino:

| Archivo | Origen |
|---|---|
| `dstorage.dll`, `dstoragecore.dll` | [DirectStorage 1.3.0](https://www.nuget.org/packages/Microsoft.Direct3D.DirectStorage/1.3.0) |
| `D3D12\D3D12Core.dll` | [DirectX 12 Agility SDK](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12) |
| `SDL3.dll` | [SDL 3](https://github.com/libsdl-org/SDL/releases) |
| `bin\fsr\*_dx12.dll` | [AMD FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) |
| `bin\xess\*.dll` (opcional) | [Intel XeSS](https://github.com/intel/xess/releases) |
| `bin\fsr\amd_fidelityfx_denoiser_dx12.dll` (opcional, Ray Regeneration) | El mismo SDK, etiqueta `v2.4.0`; [detalle](source/docs/hntr-fsr-y-ray-regeneration.md#dll) |

Las reglas para cambiar y probar el código están en [AGENTS.md](source/AGENTS.md).

## Organización del código

| Carpeta | Contenido |
|---|---|
| `source/launcher-hntr` | El lanzador (Tauri, TypeScript y Rust) |
| `source/launcher` | La biblioteca que usa: arranque, preparación, partidas y mods |
| `source/crates`, `source/apps` | El motor |
| `source/tools` | Conversor y preparador de texturas |
| `source/docs` | Documentación técnica; la que no empieza por `hntr-` es heredada, en inglés, y describe otro lanzador |

Lo pendiente está en el [plan de mejoras](source/docs/hntr-plan-mejoras.md).

## Créditos y licencia

HNTR parte de LarpMoreBetter 0.9.1, basado en larp-frontier de CuddlyBlanket. El contador de FPS viene de VODKA y el diseño del lanzador, de Vodka Continued, ambos de skuza y colaboradores. Las protecciones contra cierres vienen de Suspect y sus fuentes. La lista completa está en [CREDITS.md](source/CREDITS.md).

Se distribuye bajo la [GPL 3.0 o posterior](LICENSE.md). Los componentes de terceros conservan sus propias licencias. No tiene relación con AMD, Microsoft ni con los autores de ningún juego.
