<p align="center"><img src="source/launcher-hntr/src-tauri/icons/icon.png" alt="HNTR" width="128" height="128"></p>

# HNTR · Radeon y Windows 11

**Un motor y un lanzador hechos solo para AMD.** HNTR ejecuta en Windows 11 un título de Xbox Series (GDK) del que ya tengas una copia, con DirectX 12 y ajustado para Radeon RDNA 4.

HNTR:

- convierte el juego una vez y prepara de antemano los shaders y las texturas para tu gráfica;
- escala con FSR y genera cuadros con FSR ×2;
- reúne ajustes, partidas, mods y registros en un lanzador en español;
- guarda todo en una sola carpeta, que puedes mover entera.

> **No incluye ningún archivo del juego.** Tienes que aportar tu propia copia legal.

![Lanzador de HNTR, pantalla de inicio](source/docs/imagenes/lanzador.jpg)

[Cómo empezar](#cómo-empezar) · [Rendimiento](#rendimiento) · [Ajustes](source/docs/hntr-ajustes.md) · [Solución de problemas](source/docs/hntr-problemas.md) · [Compilar](#compilar)

---

## Qué trae HNTR

| | |
| --- | --- |
| **Motor** | Nativo de Direct3D 12, con shaders y texturas preparados antes de jugar |
| **Escalado** | FSR en Calidad, Equilibrado y Rendimiento; XeSS y DittoSR como alternativas |
| **Generación de cuadros** | FSR ×2 |
| **Trazado de rayos** | Un solo ajuste con cuatro escalones: Rendimiento, Equilibrado, Calidad y Ultra |
| **Ray Regeneration** | Filtro de reflejos de AMD para RDNA 4, opcional y [experimental](source/docs/hntr-fsr-y-ray-regeneration.md) |
| **Imagen** | Texturas para la resolución de tu pantalla y árboles con detalle hasta más lejos |
| **Latencia** | Anti-Lag 2 de AMD, opcional |
| **Contador (F9)** | FPS y uso de la gráfica; el completo añade reloj, vatios y temperatura |
| **Ajustes en el juego (F10)** | Cambia la imagen sin salir de la partida |
| **Estabilidad** | [Protecciones contra cierres conocidos](source/docs/hntr-estabilidad.md), modo estable y diagnóstico de fallos de la gráfica |
| **Partidas** | Copias de seguridad y restauración desde el lanzador |
| **Lanzador** | Nueve secciones con buscador, una explicación en cada opción y dos temas: «Cristal» y «Atardecer» |

| Gráficos | Iluminación y rayos |
| --- | --- |
| ![Sección de gráficos](source/docs/imagenes/lanzador-graficos.jpg) | ![Sección de iluminación y rayos](source/docs/imagenes/lanzador-rayos.jpg) |

Capturas de la interfaz con datos de ejemplo.

## Rendimiento

Medido en una Radeon RX 9060 XT de 16 GB con un Ryzen 7 5700X, a 2560×1440 con HDR, FSR Calidad y generación ×2. Son **FPS reales**: los que dibuja el motor, sin contar los generados.

| Recorrido | FPS reales | 1 % más lento |
| --- | --- | --- |
| Ciudad, costa y casa | **43,2** | 34,0 |
| Conducción rápida (150 y 220 km/h) | **38,5** | 27,5 |

| Trazado de rayos | FPS reales | 1 % más lento |
| --- | --- | --- |
| Equilibrado | 42,9 | 33,1 |
| Calidad | 42,9 | 33,5 |
| Ultra | 40,2 | 28,3 |

Son recorridos automáticos con la cámara. [Todas las medidas, el método y lo que está probado](source/docs/hntr-mediciones.md).

## Requisitos

| | |
| --- | --- |
| Sistema | Windows 11 de 64 bits, en un disco NTFS |
| Gráfica | Radeon con trazado de rayos y mesh shaders. Probado en una RX 9060 XT de 16 GB; en las demás, sin probar |
| Procesador | x86-64 con AVX2. Se compila a medida para Zen 3 y Zen 4 |
| Espacio | Unos 65 GB libres además del juego; mejor en un SSD NVMe |
| Juego | Tu copia. Las protecciones contra cierres actúan con la versión 1.0.2.1 de Series X |

## Cómo empezar

1. [Compila e instala HNTR](#compilar) en la carpeta que quieras y abre `HNTR.exe`.
2. Elige la carpeta de tu copia del juego.
3. Pulsa **Preparar**. Es larga y se hace una vez; se puede pausar y seguir después.
4. Pulsa **Jugar**.

Si cambias HDR, usa **Sistema → Volver a preparar** para rehacer los shaders.

## Teclas

| Tecla | Qué hace |
| --- | --- |
| F9 | Contador de FPS: apagado, simple o completo |
| F10 | Ajustes dentro del juego; libera el ratón |
| Mayús+F10 | Menú clásico |
| Alt+Intro | Ventana sin bordes |
| Alt+Tab | Libera el ratón |

Los ajustes se guardan en `lmb.toml`. [Lista completa y valores](source/docs/hntr-ajustes.md).

## Dónde se guarda cada cosa

Todo está dentro de la carpeta de HNTR.

| Qué | Dónde |
| --- | --- |
| Ajustes | `lmb.toml` |
| Partidas y sus copias | `data\<título>\saves` y `data\<título>\save-backups` |
| Mods | `mods` |
| Texturas y shaders preparados | `packs` y `cache\baked` |
| Registros | `logs` y `larp-startup.log` |
| Informe de cierres | `data\<título>\crashes.log` y `crash.dmp` |

`<título>` es el identificador del juego, un código de ocho caracteres. Revisa `crash.dmp` y los registros antes de compartirlos: pueden contener datos de tu equipo.

## Compilar

Necesitas Visual Studio 2022 con C++, el SDK de Windows, Rust (la versión se elige sola con `rust-toolchain.toml`), Node.js, pnpm, Git y PowerShell 7.4 o posterior. Desde `source`:

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Juego 'D:\Juegos\MiJuego'
```

Compila, instala en esa carpeta, prepara el juego y borra los archivos intermedios. Conserva tus partidas, ajustes, mods y texturas. El procesador se detecta solo; `-Cpu` lo cambia.

### Componentes que no están en el repositorio

Los necesarios deben estar ya en la carpeta de destino:

| Archivo | Origen |
| --- | --- |
| `dstorage.dll`, `dstoragecore.dll` | [DirectStorage 1.3.0](https://www.nuget.org/packages/Microsoft.Direct3D.DirectStorage/1.3.0) |
| `D3D12\D3D12Core.dll` | [DirectX 12 Agility SDK](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12) |
| `SDL3.dll` | [SDL 3](https://github.com/libsdl-org/SDL/releases) |
| `bin\fsr\*_dx12.dll` | [AMD FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) |
| `bin\xess\*.dll` (opcional) | [Intel XeSS](https://github.com/intel/xess/releases) |
| `bin\fsr\amd_fidelityfx_denoiser_dx12.dll` (opcional, Ray Regeneration) | El mismo SDK, etiqueta `v2.4.0`; [detalle](source/docs/hntr-fsr-y-ray-regeneration.md#dll) |

## Código y documentación

| Carpeta | Contenido |
| --- | --- |
| `source/launcher-hntr` | El lanzador (Tauri, TypeScript y Rust) |
| `source/launcher` | La biblioteca que usa: arranque, preparación, partidas y mods |
| `source/crates`, `source/apps` | El motor |
| `source/tools` | Conversor y preparador de texturas |
| `source/docs` | Documentación. La que no empieza por `hntr-` es heredada, en inglés, y describe otro lanzador |

[Ajustes](source/docs/hntr-ajustes.md) · [Mediciones](source/docs/hntr-mediciones.md) · [Problemas y preguntas](source/docs/hntr-problemas.md) · [Estabilidad](source/docs/hntr-estabilidad.md) · [Latencia](source/docs/hntr-latencia.md) · [FSR y Ray Regeneration](source/docs/hntr-fsr-y-ray-regeneration.md) · [Plan de la 1.3.0](source/docs/hntr-plan-1.3.0.md) · [Reglas para contribuir](source/AGENTS.md)

## Créditos y licencia

HNTR parte de LarpMoreBetter 0.9.1, basado en larp-frontier de CuddlyBlanket. El contador de FPS viene de VODKA y el diseño del lanzador, de Vodka Continued, ambos de skuza y colaboradores. Las protecciones contra cierres vienen de Suspect y sus fuentes; parte de la distancia de árboles, de Coroq. La lectura de la gráfica usa la interfaz ADLX de AMD. La lista completa está en [CREDITS.md](source/CREDITS.md).

Se distribuye bajo la [GPL 3.0 o posterior](LICENSE.md). Los componentes de terceros conservan sus propias licencias. No tiene relación con AMD, Microsoft ni con los autores de ningún juego.
