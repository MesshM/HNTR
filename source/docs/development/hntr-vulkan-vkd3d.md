# Vulkan jugable en Windows

[Plan](hntr-vulkan-tareas.md) · [Arquitectura](architecture.md) · [Caché](shader-cache.md#hntr-vulkan)

**Estado** — El juego arranca, carga la partida y se juega en Vulkan en la RX 9060 XT (controlador AMD 26.12.1, Windows 11). Es experimental y DX12 sigue siendo el valor inicial. Ninguna otra tarjeta probada.

## Decisión

El motor gráfico son unas 218 000 líneas escritas para D3D12. En lugar de reescribirlo, sus llamadas pasan por [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) 3.2, que implementa D3D12 sobre Vulkan, y por la DXGI de [DXVK](https://github.com/doitsujin/dxvk) 3.2.1. Es la ruta que VODKA ya usa en Linux. Sus autores no dan soporte a juegos en Windows.

El motor Vulkan propio (`larp-vulkan`, `larp-spirv`, VK-01 a VK-04) queda como experimento aparte, detrás de la característica `vulkan` de Cargo. No dibuja el juego.

## Cómo funciona

- **Elección.** `--gpu-api dx12|vulkan`, por encima de `LARP_GPU_API`, por encima de DX12. El lanzador la guarda en Ajustes → Avanzado → Rendering. Se decide en `apps/larp/src/gpu_api.rs` antes de los mods y de la GPU. Si Vulkan no puede empezar, el juego se detiene y lo explica. Nunca pasa a DX12 en silencio.
- **Bibliotecas.** `dxgi.dll`, `d3d12core.dll` y `d3d12.dll` en la carpeta `vulkan` junto a `vodka.exe`, o en `LARP_VULKAN_PATH`. `vodka.exe` carga D3D12 y DXGI en diferido y `larp-gpu/src/vulkan_host.rs` ocupa antes esos nombres. `scripts/get-vulkan.ps1` las instala con su SHA-256 fijado.
- **Wine y vkd3d son preguntas distintas.** `vulkan_host::on_vkd3d()` responde por la biblioteca y `host::on_wine()` por el sistema. En Vulkan se aplican las políticas que VODKA ya tenía para vkd3d-proton.
- **FSR.** La DLL de AMD para D3D12 solo ofrece FSR 3.1 sobre vkd3d-proton. `larp-gpu/src/ffxvk.rs` usa las DLL Vulkan de AMD con las imágenes y la lista de vkd3d-proton: escalado 4.1.2 y generación 4.0.2. Sin ellas se usa la de D3D12. DLSS y XeSS no se ofrecen. Una elección de XeSS o DLSS guardada para DX12 pasa a FSR en Vulkan sin cambiar el ajuste.
- **Memoria de FSR.** La biblioteca Vulkan de AMD pide memoria sin caché para sus modelos y va hasta tres veces más lenta. `larp-gpu/src/ffxvk/procedures.rs` le da la misma memoria con caché. `LARP_FSR_VK_UNCACHED=1` lo desactiva. [Medidas](hntr-rendimiento.md).
- **Subidas de cada cuadro.** En AMD van por la cola gráfica y no por la de copias. Mejora los peores momentos. `LARP_PRELUDE_UPLOADS=0` lo desactiva.
- **Caché.** Shaders y pipelines en `<caché>/vkd3d`. Las texturas y datos del juego se comparten. La primera vez se copia el historial de pipelines de DX12, que describe lo que pide el juego y no depende de la API.
- **Pipelines bajo demanda.** El compilador Vulkan de AMD gasta unos 3 s de CPU por pipeline gráfico. El juego crea unos 90 000 y dibuja con unos pocos miles. En Vulkan solo se preparan los ya dibujados y el resto cuando aparecen. `LARP_VULKAN_ALL_PIPELINES=1` los crea todos y puede tardar horas. La preparación completa se convierte en equilibrada.

## Comprobado

| Prueba | Resultado |
| --- | --- |
| 70 pruebas de hardware del motor | DX12 58, Vulkan 57. Fallan las mismas 12 por falta de archivos o entorno. La otra pide la capa de depuración de Microsoft |
| Cadena de presentación | SDR, 10 bits, HDR10 y scRGB, tres tamaños, con y sin sincronización |
| Escalado FSR 4.1.2 | El píxel central de cuatro cuadros difiere de DX12 en 6 niveles de 255 como máximo |
| Generación FSR 4.0.2 | Un cuadro móvil queda en la misma posición que en DX12, justo a mitad de camino |
| Preparación | 25 758 de 25 986 shaders y 25 757 pipelines en 14 minutos, con los reemplazos de HNTR y otra compilación a la vez. Ahora se usa la equilibrada: 7 295 pipelines en 8 minutos, con parte de la caché ya hecha. Los 228 omitidos no llevan un programa utilizable |
| Juego | Inicio, carga, interior y exterior, y cierre de ventana. Unas 7 000 llamadas de dibujo por cuadro |

## Rendimiento

**Con la r5, Vulkan da 34,6 FPS base en `fast-drive`, y la r4 en DX12 daba 37,4.** Son medidas de ejecutables distintos. [Detalle](hntr-rendimiento.md). Lo que sigue es la primera medida, con la r2.

La misma partida desde la carga, 2560×1440, FSR Calidad, generación ×2, HDR apagado, pipelines bajo demanda y caché caliente. Tres pasadas por API, alternas desde la segunda, sin mover al personaje. Medianas de intervalos de cinco segundos con al menos 4 000 dibujos.

| | FPS base | Mediana | P95 | P99 | Pico |
| --- | --- | --- | --- | --- | --- |
| DX12 | 35,0 · 35,4 · 35,0 | 27,9 – 28,4 ms | 34,7 – 36,1 ms | 38,1 – 40,1 ms | 43,7 – 45,3 ms |
| Vulkan | 30,1 · 27,8 · 28,0 | 33,3 – 35,6 ms | 37,3 – 42,9 ms | 42,3 – 48,3 ms | 45,0 – 50,8 ms |

**Vulkan es entre un 14 y un 21 % más lento en esta escena.** Las capturas estaban activas en ambas API y el ejecutable era una compilación sin LTO. No es una medida de rendimiento final, pero no hay ningún indicio de ventaja. DX12 sigue recomendado para jugar.

## Pendiente

- Partida larga, conducción rápida, cinemáticas, cambio de modo de FSR en F10, Alt+Tab y HDR en pantalla: necesitan una persona.
- Comparación visual del mismo instante. Las capturas de esta prueba no coinciden en el tiempo.
- NVIDIA y otras AMD.
- vkd3d-proton avisa de muchas vistas por recurso («Intense view map pressure»). Vigilar la memoria en sesiones largas.
- Tirones la primera vez que aparece un material nuevo, por la compilación bajo demanda.
