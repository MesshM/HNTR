# Rendimiento en RX 9060 XT y Ryzen 7 5700X

Único equipo que se optimiza y se prueba. Objetivo: 35 FPS base estables, para que la generación de FSR se vea fluida, sin perder calidad.

## Dónde está el límite

Medido el 2026-12-26 con la r3 instalada, 2560×1440, FSR Calidad, generación ×2, HDR y ray tracing, sobre una copia de la partida. Una pasada por fila, 70 s en el mundo. La partida carga en dos escenas distintas y solo se comparan filas de la misma.

| Escena de unos 7 600 dibujos, DX12 | FPS base | P95 |
| --- | --- | --- |
| Base | 36,8 | 29,8 ms |
| Resolución interna mínima | 39,8 | 27,1 ms |
| `LARP_SUBMIT_AHEAD=1` | 37,2 | 29,4 ms |
| `LARP_OBJECT_DIRECT=1` | 37,3 | 29,4 ms |
| `LARP_THIN_THREADS=6` | 37,4 | 29,4 ms |
| `LARP_THIN_SPIN_US=200` | 36,9 | 30,2 ms |
| `LARP_PRELUDE_UPLOADS=all` y copias en la cola gráfica | 35,3 | 30,9 ms |

- **El techo lo pone la CPU.** Con un cuarto de los píxeles solo se ganan 3 FPS.
- Ningún interruptor mejora fuera del ruido. No se cambia ningún valor inicial.
- El hilo del juego pasa 14 ms por cuadro en `ExecuteCommandLists`, esperando a los hilos que traducen las listas.
- La gráfica queda parada 3,3 ms por cuadro detrás de la cola de copias, que sube unos 24 MB de búferes. Quitar esas copias no dio más FPS, porque no es lo que limita.
- Conduciendo, DX12 (r1) dio 33 FPS entre 7 000 y 9 000 dibujos y 29 por encima. Vulkan (r2), 27 y 27. Los recorridos no eran el mismo.

## Por qué Vulkan va más lento

Tiempo de gráfica por cuadro con `LARP_CARD_TIMES=1`. Las escenas no eran la misma, así que solo orienta.

| | DX12 | Vulkan |
| --- | --- | --- |
| Parada detrás de la cola de copias | 3,3 ms | 6,1 ms |
| Escalado FSR | 1,5 ms | 3,8 ms |
| Construcción de estructuras de rayos | 1,9 ms | 3,5 ms |
| Programas del juego, los más pesados | parecidos | parecidos |

Los shaders no son la causa. Escribirlos para Vulkan no recuperaría la diferencia.

## Siguiente paso

Compilar el motor para Zen 3 y con optimización guiada por perfil (PGO). `build-release.ps1 -PgoProfdata` ya lo admite. Hace falta `llvm-tools` y una partida grabada con un ejecutable instrumentado.

PengVIn tiene versiones propias para RDNA 4 de los programas de iluminación, rayos y vehículos. Ahorrarían tiempo de gráfica, que ahora no es el límite. Quedan para después.

## Parpadeos en Vulkan

En agua y tierra, vistos por el usuario. Sin reproducir ni corregir.
