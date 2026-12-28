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
| Versión | HNTR 1.1.0 (`6de3099`) |
| Gráfica | AMD Radeon RX 9060 XT 16 GB, controlador 32.0.32031.5009 (Adrenalin 26.12.1) |
| Procesador | AMD Ryzen 7 5700X (8 núcleos, 16 hilos) |
| Memoria | 64 GiB |
| Sistema | Windows 11 Pro 25H2, compilación 26200.10251; plan de energía «Ultimate Performance» |
| Juego | Compilación 1.0.2.1, perfil `series-x` |
| Pantalla | 2560×1440, HDR, pantalla completa, sin VSync ni límite de FPS en HNTR |
| Escalado y generación (base) | FSR Calidad (1712×960), generación de cuadros FSR ×2 |
| Opciones (base) | Anti-Lag 2 y Ray Regeneration apagados, sin desenfoque de movimiento ni viñeta, contador simple |
| Trazado de rayos del juego | Reflejos `Low`, iluminación global `Medium`, sombras de rayos `Low`, BVH `High` |
| Otros ajustes del juego | Iluminación `Medium`; sombras, texturas y pelo `High`; agua y volumétricos `Custom` |

## Rendimiento

Medido el 28-12-2026 con HNTR 1.1.0. Los **FPS reales** son los cuadros que dibuja el motor del juego. Los **FPS mostrados** incluyen los generados. El objetivo del proyecto son **35 FPS reales estables**.

En cada casilla está la media de las pasadas y, entre paréntesis, el mínimo y el máximo.

### Qué dicen las cifras

- **La media supera los 35 FPS reales. El 1 % más lento no llega** en la ciudad (33,0) ni en los recorridos rápidos (28,8 a 150 km/h y 27,6 a 220 km/h).
- **Ray Regeneration cuesta un 17 %** de FPS reales. La cifra incluye trazar los reflejos opacos a resolución completa, que se activa con ella.
- **La generación ×2 baja los FPS reales:** 48,5 sin ella y 43,6 con ella. La medida sin generación es de una sola pasada.
- **Anti-Lag 2 cuesta un 1 %** de FPS reales. Su 1 % más lento sale algo mejor (35,0 frente a 34,2), una diferencia pequeña. **Su latencia no se ha medido.**
- **FSR Equilibrado da un 7 % más y Rendimiento un 13 % más** que Calidad. La calidad de imagen no se ha comparado.

### Resumen por opción (recorrido corto)

Ciudad, costa y casa juntas.

| Configuración | Pasadas | FPS reales | Frente a la base | 1 % más lento | p99 (ms) | FPS mostrados | Memoria de vídeo, pico (MiB) |
|---|---|---|---|---|---|---|---|
| Base (Calidad, ×2) | 3 | 43,6 (43,6–43,7) | — | 34,2 (33,9–34,4) | 28,0 (27,9–28,2) | 87,3 (87,2–87,3) | 9390 |
| Anti-Lag 2 | 2 | 43,2 (43,2–43,2) | −1,0 % | 35,0 (34,9–35,1) | 27,6 (27,5–27,7) | 86,4 (86,3–86,5) | 9358 |
| Ray Regeneration | 2 | 36,1 (36,1–36,2) | −17,2 % | 27,6 (27,5–27,7) | 34,6 (34,4–34,8) | 72,2 (72,1–72,4) | 9715 |
| FSR Equilibrado | 2 | 46,7 (46,6–46,9) | +7,1 % | 37,0 (36,3–37,6) | 25,9 (25,5–26,3) | 93,5 (93,3–93,7) | 9143 |
| FSR Rendimiento | 2 | 49,3 (49,2–49,3) | +12,9 % | 39,8 (39,3–40,3) | 24,2 (24,0–24,4) | 98,5 (98,5–98,6) | 8898 |
| Sin generación de cuadros | 1 | 48,5 | +11,2 % | 37,8 | 25,0 | 48,5 | 9117 |

### Recorrido oficial por zona (base, 2 pasadas)

Recorrido `virage-reference` de VIrage.

| Zona | FPS reales | 1 % más lento | p99 (ms) | Peor cuadro (ms) | FPS mostrados | Memoria de vídeo, pico (MiB) |
|---|---|---|---|---|---|---|
| Carretera de los cayos | 51,5 (51,3–51,6) | 44,6 (44,3–44,9) | 21,9 (21,8–21,9) | 25,1 | 103,0 (102,7–103,3) | 8250 |
| Ciudad | 41,8 (41,6–42,1) | 33,0 (32,9–33,1) | 29,1 (28,7–29,5) | 33,8 | 83,6 (83,1–84,1) | 9358 |
| Costa | 45,4 (45,4–45,5) | 38,2 (37,9–38,4) | 25,1 (25,1–25,1) | 32,8 | 90,9 (90,7–91,0) | 9508 |
| Carretera del puerto | 43,8 (43,8–43,9) | 38,7 (38,6–38,7) | 25,4 (25,3–25,4) | 29,2 | 87,6 (87,5–87,8) | 8784 |
| Interior de una casa | 44,0 (43,9–44,0) | 35,3 (34,9–35,7) | 27,5 (27,4–27,5) | 32,8 | 87,9 (87,9–88,0) | 9321 |
| Rápido, 150 km/h | 39,0 (39,0–39,1) | 28,8 (28,6–29,0) | 33,3 (32,9–33,7) | 45,7 | 78,1 (77,9–78,2) | 9936 |
| Rápido, 220 km/h | 38,7 (38,7–38,7) | 27,6 (27,2–27,9) | 34,1 (33,8–34,3) | 59,0 | 77,4 (77,4–77,4) | 9786 |
| **Total** | 41,8 (41,8–41,8) | 29,2 (29,0–29,5) | 32,5 (32,3–32,8) | 59,0 | 83,6 (83,5–83,7) | 9936 |

### Comparación por zona (recorrido corto)

FPS reales:

| Configuración | Pasadas | Ciudad | Costa | Casa |
|---|---|---|---|---|
| Base (Calidad) | 3 | 41,7 (41,6–41,7) | 45,4 (45,2–45,5) | 43,9 (43,8–44,0) |
| Anti-Lag 2 | 2 | 41,2 (41,0–41,3) | 45,0 (45,0–45,1) | 43,5 (43,4–43,6) |
| Ray Regeneration | 2 | 34,1 (34,1–34,1) | 38,0 (37,9–38,1) | 36,3 (36,3–36,4) |
| FSR Equilibrado | 2 | 44,4 (44,3–44,5) | 48,5 (48,5–48,5) | 47,5 (47,3–47,8) |
| FSR Rendimiento | 2 | 46,0 (46,0–46,1) | 51,4 (51,4–51,4) | 50,6 (50,6–50,7) |
| Sin generación | 1 | 45,8 | 50,9 | 49,0 |

1 % más lento, en FPS reales:

| Configuración | Pasadas | Ciudad | Costa | Casa |
|---|---|---|---|---|
| Base (Calidad) | 3 | 33,0 (32,6–33,5) | 38,4 (38,4–38,6) | 35,2 (34,3–35,7) |
| Anti-Lag 2 | 2 | 34,1 (34,0–34,3) | 38,7 (38,4–39,0) | 35,3 (35,3–35,4) |
| Ray Regeneration | 2 | 26,5 (26,5–26,5) | 32,8 (32,6–33,0) | 29,4 (29,3–29,5) |
| FSR Equilibrado | 2 | 35,8 (35,0–36,5) | 41,1 (41,0–41,3) | 38,0 (37,9–38,1) |
| FSR Rendimiento | 2 | 38,6 (37,9–39,3) | 43,7 (43,6–43,8) | 40,7 (40,3–41,1) |
| Sin generación | 1 | 36,5 | 42,0 | 37,6 |

FPS mostrados:

| Configuración | Pasadas | Ciudad | Costa | Casa |
|---|---|---|---|---|
| Base (Calidad) | 3 | 83,3 (83,2–83,5) | 90,8 (90,5–91,0) | 87,9 (87,7–88,1) |
| Anti-Lag 2 | 2 | 82,3 (82,0–82,6) | 90,1 (89,9–90,2) | 87,0 (86,9–87,1) |
| Ray Regeneration | 2 | 68,2 (68,1–68,2) | 76,0 (75,7–76,2) | 72,7 (72,5–72,9) |
| FSR Equilibrado | 2 | 88,8 (88,6–89,0) | 97,0 (96,9–97,0) | 95,1 (94,6–95,5) |
| FSR Rendimiento | 2 | 92,1 (92,0–92,1) | 102,8 (102,8–102,9) | 101,3 (101,3–101,4) |
| Sin generación | 1 | 45,8 | 50,9 | 49,0 |

Otras opciones (`LARP_FG_REAL_AHEAD`, `LARP_LIGHTING_OWN_VIEW` y `LARP_WATER_GLASS`) solo tienen una pasada cada una, del 27-12-2026, sin diferencias que se puedan dar por ciertas.

### Cómo se midió

- [VIrage 1.0.0](https://github.com/VIrage-bench/VIrage/releases/tag/v1.0.0) con el guion [medir-virage.ps1](source/scripts/medir-virage.ps1): cada pasada es un proceso y una partida nuevos, con cámara automática, clima soleado y de 12:00 a 22:00.
- Con otros programas abiertos en segundo plano; carga ajena media por debajo del 5 % de CPU. Sin teclado ni ratón y con el juego siempre en primer plano.
- Se descartaron dos pasadas del recorrido oficial por carga ajena.
- **1 % más lento:** media, en FPS, del 1 % de cuadros más largos. **p99:** el 99 % de los cuadros tardó ese tiempo o menos.
- **FPS mostrados:** presentaciones que cuenta Windows. No miden lo que llega a la pantalla.
- **Total:** se calcula juntando los cuadros de todas las zonas, no promediando filas.
- La primera zona de cada pasada empieza con las cachés en frío, tras 5 s de calentamiento que no cuentan.
- **No cubre** conducir a mano, andar, menús, mapa, misiones, combate, lluvia, cargar o guardar, sesiones largas, latencia ni calidad de imagen.

## Qué está probado y qué no

| Probado en el juego | Sin probar |
|---|---|
| Arrancar desde el lanzador y salir (1.1.0) | Guardar y cargar en la 1.1.0, cuyo código de guardado cambió |
| Recorridos automáticos de VIrage (1.1.0) | Conducir a mano, mapa, menús, F10 y Alt+Intro |
| Cargar partida, mapa y subir a vehículos (antes de la 1.1.0) | Sesión larga con las protecciones de la 1.1.0 |
| 23 minutos seguidos sin errores (antes de la 1.1.0) | Restaurar una copia e instalar un mod desde el lanzador |
| Encender y apagar Anti-Lag 2 y Ray Regeneration en el lanzador | Pausa larga, `LARP_SCRIPT_RATE` y el efecto de `LARP_WATER_GLASS` |
| FPS con FSR Calidad, Equilibrado y Rendimiento | Cuánto reduce la latencia Anti-Lag 2 |
| FPS con Anti-Lag 2, Ray Regeneration y sin generación | Calidad de imagen de los modos de FSR |
| | Cualquier gráfica que no sea la RX 9060 XT |

Las protecciones contra cierres no se pueden dar por comprobadas hasta que se produzca la situación que evitan.

## Funciones y estado

| Función | De fábrica | Estado |
|---|---|---|
| Modo nativo (conversión y preparación previa) | Activado | En uso |
| Escalado FSR: Calidad, Equilibrado y Rendimiento | Se elige en el lanzador | Medidos; imagen sin comparar |
| Generación de cuadros FSR | Se elige en el lanzador | Medida en ×2 y apagada |
| XeSS y DittoSR como escaladores | Se eligen en el lanzador | Sin medir |
| Contador de FPS (F9) | Se elige | En uso |
| Protecciones contra cierres | Activado | Ver [estabilidad](source/docs/hntr-estabilidad.md) |
| Corrección de cuadros oscuros al sol | Activado | No tiene interruptor |
| Luz en varios hilos sincronizada (`LARP_LIGHTING_3WAY_SYNC`) | Activado (`past46`) | Probado |
| Volcado pequeño tras un cierre (`LARP_CRASH_MINIDUMP`) | Activado | Se queda en tu equipo |
| Anti-Lag 2 | Apagado | Cuesta un 1 % de FPS reales; latencia sin medir |
| Cuadros reales en cola (`LARP_FG_REAL_AHEAD`) | Apagado | Sin errores, sin mejora demostrada |
| Luz con vista propia (`LARP_LIGHTING_OWN_VIEW`) | Apagado | Sin diferencias a la vista |
| Cristal bajo el agua (`LARP_WATER_GLASS`) | Apagado | Efecto sin ver |
| Guiones a 60 FPS sin límite (`LARP_SCRIPT_RATE`) | Apagado | Sin probar |
| FSR Ray Regeneration | Apagado | **Experimental**: fallo de imagen y 17 % menos de FPS reales |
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

- **Ray Regeneration estropea un reflejo:** en un cristal que hace de espejo, de día, la ventana reflejada sale apagada, violeta y con bordes rotos. Se repite siempre. Cuesta además un 17 % de FPS reales (de 43,6 a 36,1).
- **El 1 % más lento no llega a 35 FPS reales** en la ciudad (33) ni en los recorridos rápidos (28 a 29).
- **Tirones a gran velocidad:** en el recorrido a 220 km/h el peor cuadro llegó a 59 ms, frente a 25 a 46 ms en el resto.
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
| Van pocos FPS reales | Apaga Ray Regeneration (de 36,1 a 43,6 en las pruebas). FSR Equilibrado da un 7 % más que Calidad y Rendimiento un 13 % más |
| Cristales negros vistos desde debajo del agua | `LARP_WATER_GLASS = "1"` |
| Ray Regeneration no hace nada | Falta su DLL en `bin\fsr` o no es la versión 1.2.x. El registro dice el motivo |

Antes de compartir `crash.dmp` o un registro, revísalo: puede contener datos de tu equipo.

## Preguntas

**¿Trae el juego?** No.

**¿Funciona en NVIDIA, Intel o Linux?** No es un objetivo y no se ha probado. HNTR es solo para AMD en Windows 11.

**¿Qué FPS de las tablas son los que dibuja el juego?** Los «reales». Los «mostrados» incluyen los cuadros generados.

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
