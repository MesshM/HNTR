# HNTR

Motor de compatibilidad y lanzador para jugar en **Windows 11 con Ryzen y Radeon RDNA 4** a un título de Xbox Series (GDK) que ya tengas. Funciona con DirectX 12.

![Lanzador de HNTR](source/docs/imagenes/lanzador.jpg)

> **No incluye ningún archivo de juego.** Tienes que aportar tu propia copia legal.

## Novedades de la 1.1

- **Más estable.** Protecciones contra cierres conocidos del juego: al arrancar, en zonas llenas, tras pausas largas y en algunas misiones. Vienen de Suspect y de los proyectos que cita.
- **Partidas más seguras.** El guardado espera si otro programa tiene abierta la carpeta, y las copias no incluyen guardados a medio escribir. Antes de jugar con mods se hace una copia obligatoria.
- **Luz.** Corrige una carrera entre hilos que podía dar bloques o luz errónea, y los cuadros oscuros al sol.
- **Anti-Lag 2** (apagado): menos retraso entre el mando y la pantalla. Se cambia con F10 o en el lanzador.
- **FSR Ray Regeneration** (experimental, apagado): la IA de AMD filtra los reflejos. Baja los FPS y algún reflejo en cristal puede verse mal. Necesita una DLL más; está en [su documento](source/docs/hntr-fsr-y-ray-regeneration.md).

## Qué trae desde la 1.0

- **Modo nativo.** Convierte el juego una sola vez y prepara de antemano los shaders y las texturas para tu gráfica.
- **Solo AMD.** Escalado y generación de cuadros con FSR; también XeSS y DittoSR como escaladores.
- **Lanzador en español** con ajustes, partidas y copias de seguridad, mods y registros.
- **Contador de FPS** con F9 y ajustes dentro del juego con F10.
- **Todo en una carpeta.** Ajustes, partidas, caché y registros viven junto al programa. No usa AppData y se puede mover.

## Requisitos

| | |
|---|---|
| Sistema | Windows 11 de 64 bits, en un disco NTFS |
| Gráfica | Radeon con trazado de rayos y mesh shaders. Probado solo en una RX 9060 XT de 16 GB |
| Procesador | x86-64 con AVX2. Se compila a medida para Zen 3 y Zen 4 |
| Espacio | Unos 65 GB libres además del juego; mejor en un SSD NVMe |

## Uso

1. Abre `HNTR.exe`.
2. Elige la carpeta de tu juego y pulsa **Preparar**. Se puede pausar y seguir después.
3. Pulsa **Jugar**.

Si cambias HDR, usa **Sistema → Volver a preparar** para rehacer los shaders.

## Compilar

Necesitas Visual Studio 2022 con C++, el SDK de Windows, Rust (la versión se elige sola con `rust-toolchain.toml`), Node.js, pnpm, Git y PowerShell 7. Desde `source`:

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Juego 'D:\Juegos\MiJuego'
```

Compila, instala en esa carpeta y borra los archivos intermedios. Conserva tus partidas, ajustes, mods y texturas. El procesador se detecta solo; `-Cpu` lo cambia.

Estos componentes no están en el repositorio y deben estar ya en la carpeta de destino:

| Archivo | Origen |
|---|---|
| `dstorage.dll`, `dstoragecore.dll` | [DirectStorage 1.3.0](https://www.nuget.org/packages/Microsoft.Direct3D.DirectStorage/1.3.0) |
| `D3D12\D3D12Core.dll` | [DirectX 12 Agility SDK](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12) |
| `SDL3.dll` | [SDL 3](https://github.com/libsdl-org/SDL/releases) |
| `bin\fsr\*_dx12.dll` | [AMD FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) |
| `bin\xess\*.dll` | [Intel XeSS](https://github.com/intel/xess/releases) |

## Organización

| Carpeta | Contenido |
|---|---|
| `source/launcher-hntr` | El lanzador (Tauri, TypeScript y Rust) |
| `source/launcher` | La biblioteca que usa: arranque, preparación, partidas y mods |
| `source/crates`, `source/apps` | El motor |
| `source/tools` | Conversor y preparador de texturas |
| `source/docs` | Documentación técnica, parte de ella heredada y en inglés |

## Limitaciones

- Los 35 FPS se cumplen de media en el equipo de pruebas, pero no en los momentos más lentos.
- No hay actualizador automático.
- Otras gráficas AMD deberían funcionar, pero no se han probado.

## Próximos pasos

Optimización guiada por perfil, menos tirones y arreglar los reflejos de Ray Regeneration. Todo está en el [plan de mejoras](source/docs/hntr-plan-mejoras.md).

## Créditos y licencia

HNTR parte de LarpMoreBetter 0.9.1, basado en larp-frontier de CuddlyBlanket. El contador de FPS viene de VODKA y el diseño del lanzador, de Vodka Continued, ambos de skuza y colaboradores. La lista completa está en [CREDITS.md](source/CREDITS.md).

Se distribuye bajo la [GPL 3.0 o posterior](LICENSE.md). Los componentes de terceros conservan sus propias licencias. No tiene relación con AMD, Microsoft ni con los autores de ningún juego.
