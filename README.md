<p align="center"><img src="source/launcher-hntr/src-tauri/icons/icon.png" alt="HNTR" width="128" height="128"></p>

<h1 align="center">HNTR</h1>

<p align="center"><b>Un motor y un lanzador hechos solo para Radeon.</b><br>
Windows 11 · DirectX 12 · FSR · Trazado de rayos</p>

<p align="center">
<a href="https://github.com/MesshM/HNTR/releases/latest"><b>⬇ Descargar</b></a> ·
<a href="#cómo-empezar">Cómo empezar</a> ·
<a href="#se-buscan-probadores">Quiero probarlo</a> ·
<a href="README.en.md"><b>English</b></a>
</p>

![Lanzador de HNTR, pantalla de inicio](source/docs/imagenes/lanzador.jpg)

HNTR ejecuta en Windows 11 un título de Xbox Series (GDK) del que ya tengas una copia. Nada de perfiles genéricos: está pensado, ajustado y medido en una Radeon RDNA 4.

**Entre 38 y 49 FPS reales de media según la escena, a 1440p con HDR**, en una RX 9060 XT. Son los que dibuja el motor, antes de generar cuadros. [Todas las medidas](#rendimiento).

> **No incluye ningún archivo del juego.** Tienes que aportar tu propia copia legal.

## Por qué probarlo

- **Hecho para AMD.** FSR para escalar, generación de cuadros ×2, Anti-Lag 2 y, si quieres experimentar, los reflejos con IA de Ray Regeneration.
- **Trazado de rayos sin volverte loco.** Un solo ajuste con cuatro escalones: Rendimiento, Equilibrado, Calidad y Ultra.
- **«PC Calidad» de un clic.** Casi todo en Ultra, ajustado para no bajar de unos 28 FPS reales conduciendo por la ciudad.
- **Mide tu equipo.** Una prueba con multitudes, tormenta, persecución y explosiones que se lanza desde el propio lanzador.
- **Todo preparado antes de jugar.** Convierte el juego una vez y deja listos los shaders y las texturas para tu gráfica.
- **Cuida tu partida.** Una copia automática por cada día de juego, restauración desde el lanzador, protecciones contra cierres conocidos y un modo estable para cuando algo falla.
- **Un lanzador que se entiende.** Buscador, una explicación en cada opción y dos temas.
- **Sin letra pequeña.** Cada opción que se ha medido dice lo que cuesta, y los fallos conocidos [están escritos](source/docs/hntr-problemas.md#defectos-conocidos).
- **Una sola carpeta.** Ajustes, partidas, mods y registros juntos. Muévela entera cuando quieras.
- **Libre y gratis.** GPL 3.0, con el código aquí mismo.

| Gráficos | Iluminación y rayos |
| --- | --- |
| ![Sección de gráficos](source/docs/imagenes/lanzador-graficos.jpg) | ![Sección de iluminación y rayos](source/docs/imagenes/lanzador-rayos.jpg) |

Capturas de la interfaz con datos de ejemplo.

## Cómo empezar

1. Descarga `HNTR-…-windows-x64.zip` de [la última versión](https://github.com/MesshM/HNTR/releases/latest) y descomprímelo donde quieras, menos en AppData.
2. Abre `HNTR.exe` y elige la carpeta de tu copia del juego.
3. Pulsa **Preparar**. Es larga y se hace una vez; se puede pausar y seguir después.
4. Pulsa **Jugar**.

Los programas no están firmados, así que Windows puede avisar al abrirlos. En la página de la versión está la huella SHA-256 para comprobar tu descarga. ¿Prefieres compilarlo tú? [Aquí está cómo](#compilar).

### Requisitos

| | |
| --- | --- |
| Sistema | Windows 11 de 64 bits, en un disco NTFS |
| Gráfica | Radeon con trazado de rayos y mesh shaders. Probado en una RX 9060 XT de 16 GB; en las demás, sin probar |
| Procesador | x86-64 con AVX2 |
| Espacio | Unos 65 GB libres además del juego; mejor en un SSD NVMe |
| Juego | Tu copia, versión 1.0.2.1 de Series X |
| Componentes | [Visual C++ 2015–2022 (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe) y WebView2, que Windows 11 ya trae |

## Se buscan probadores

HNTR solo se ha probado en **un** equipo: RX 9060 XT y Ryzen 7 5700X. Si tienes otra Radeon con trazado de rayos, tu prueba vale mucho.

[Abre un aviso](https://github.com/MesshM/HNTR/issues/new) y cuenta:

- tu gráfica, tu procesador y la resolución;
- los FPS que marca **F9** con la generación apagada;
- qué falla o qué se ve raro, con una captura si puedes.

Antes de adjuntar `crash.dmp` o un registro, revísalo: puede contener datos de tu equipo.

## Rendimiento

Radeon RX 9060 XT de 16 GB y Ryzen 7 5700X, a 2560×1440 con HDR, FSR Calidad y generación ×2. Son **FPS reales**, sin contar los generados.

| Escena | FPS reales | 1 % más lento | Con «PC Calidad» |
| --- | --- | --- | --- |
| Costa | **49,1** | 42,8 | 45,9 / 40,1 |
| Campo con niebla | **41,9** | 37,6 | 40,4 / 36,7 |
| Centro de noche | **42,9** | 37,3 | 39,9 / 34,7 |
| Interior | **43,4** | 32,6 | 43,3 / 33,3 |
| Ciudad, conduciendo | **37,6** | 28,3 | 37,2 / 28,8 |

La base es el preajuste PS5 Pro con FSR Calidad y algún extra (seis pasadas); «PC Calidad», una pasada. Son recorridos automáticos con la cámara, con HNTR compilado a medida para Zen 3. [El método, todas las tablas y lo que falta por probar](source/docs/hntr-mediciones.md).

**Novedad de la 1.5.0, experimental:** un segundo motor, Vulkan, con su propio controlador para AMD. Se elige en Avanzado y vive en su carpeta, sin tocar lo de DirectX 12. En la prueba del lanzador, DirectX 12 va mejor en conjunto (persecución: 25,7 FPS en el 1 % más lento, frente a 19,5) y Vulkan gana en los espejos. La misma prueba mide ya los dos. [Medidas](source/docs/hntr-mediciones.md#los-dos-motores). [Qué es y qué no hace](source/docs/hntr-vulkan.md).

**Novedad de la 1.4.0:** tras una explosión con fuego, HNTR podía quedarse lento hasta cerrar el juego. Arreglado: en la persecución de prueba, con «PC Calidad», el 1 % más lento pasa de 22 a 26 FPS cuando sale ese efecto. En el resto rinde como la 1.3.0.

## Teclas

| Tecla | Qué hace |
| --- | --- |
| F9 | Contador de FPS: apagado, simple o completo |
| F10 | Ajustes dentro del juego; libera el ratón |
| Mayús+F10 | Menú clásico |
| Alt+Intro | Ventana sin bordes |
| Alt+Tab | Libera el ratón |

Si cambias HDR, usa **Sistema → Volver a preparar** para rehacer los shaders.

## Dónde se guarda cada cosa

Todo está dentro de la carpeta de HNTR.

| Qué | Dónde |
| --- | --- |
| Ajustes | `lmb.toml` ([lista completa](source/docs/hntr-ajustes.md)) |
| Partidas y sus copias | `data\<título>\saves` y `data\<título>\save-backups` |
| Mods | `mods` |
| Texturas y shaders preparados | `packs` y `cache\baked` |
| Todo lo del motor Vulkan, partidas incluidas | `vulkan` |
| Registros | `logs` y `larp-startup.log` |
| Informe de cierres | `data\<título>\crashes.log` y `crash.dmp` |

`<título>` es el identificador del juego, un código de ocho caracteres.

## Compilar

Necesitas Visual Studio 2022 con C++, el SDK de Windows, Rust (la versión se elige sola con `rust-toolchain.toml`), Node.js, pnpm, Git y PowerShell 7.4 o posterior. Desde `source`:

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Juego 'D:\Juegos\MiJuego'
```

El motor Vulkan pide además LLVM, glslang, WinFlexBison y Python 3 ([detalle](source/docs/hntr-vulkan.md#compilar)); con `-SinVulkan` no hacen falta.

Compila a medida para tu procesador, instala en esa carpeta, prepara el juego y borra los archivos intermedios. Conserva tus partidas, ajustes, mods y texturas.

### Componentes que no están en el repositorio

El `.zip` de cada versión ya los trae, menos XeSS. Si compilas, tienen que estar antes en la carpeta de destino:

| Archivo | Origen |
| --- | --- |
| `dstorage.dll`, `dstoragecore.dll` | [DirectStorage 1.3.0](https://www.nuget.org/packages/Microsoft.Direct3D.DirectStorage/1.3.0) |
| `D3D12\D3D12Core.dll` | [DirectX 12 Agility SDK](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12) |
| `SDL3.dll` | [SDL 3](https://github.com/libsdl-org/SDL/releases) |
| `bin\fsr\*_dx12.dll` | [AMD FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) |
| `bin\xess\*.dll` (opcional) | [Intel XeSS](https://github.com/intel/xess/releases) |
| `bin\fsr\amd_fidelityfx_denoiser_dx12.dll` (opcional, Ray Regeneration) | El mismo SDK, etiqueta `v2.4.0`; [detalle](source/docs/hntr-fsr-y-ray-regeneration.md) |

## Código y documentación

| Carpeta | Contenido |
| --- | --- |
| `source/launcher-hntr` | El lanzador (Tauri, TypeScript y Rust) |
| `source/launcher` | La biblioteca que usa: arranque, preparación, partidas y mods |
| `source/crates`, `source/apps` | El motor |
| `source/tools` | Conversor y preparador de texturas |
| `source/docs` | Documentación. La que no empieza por `hntr-` es heredada, en inglés, y describe otro lanzador |

[Ajustes](source/docs/hntr-ajustes.md) · [Mediciones](source/docs/hntr-mediciones.md) · [Problemas y preguntas](source/docs/hntr-problemas.md) · [Estabilidad](source/docs/hntr-estabilidad.md) · [Latencia](source/docs/hntr-latencia.md) · [FSR y Ray Regeneration](source/docs/hntr-fsr-y-ray-regeneration.md) · [Reglas para contribuir](source/AGENTS.md)

## Créditos y licencia

HNTR parte de LarpMoreBetter 0.9.1, basado en larp-frontier de CuddlyBlanket. El contador de FPS viene de VODKA y el diseño del lanzador, de Vodka Continued, ambos de skuza y colaboradores. Las protecciones contra cierres vienen de Suspect y sus fuentes; parte de la distancia de árboles, de Coroq. La lectura de la gráfica usa la interfaz ADLX de AMD. La lista completa está en [CREDITS.md](source/CREDITS.md).

Se distribuye bajo la [GPL 3.0 o posterior](LICENSE.md). Los componentes de terceros conservan sus propias licencias. No tiene relación con AMD, Microsoft ni con los autores de ningún juego.
