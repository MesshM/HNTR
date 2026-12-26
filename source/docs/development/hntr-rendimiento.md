# Rendimiento en RX 9060 XT y Ryzen 7 5700X

Único equipo que se optimiza y se prueba. Objetivo: 35 FPS base estables, para que la generación de FSR se vea fluida, sin perder calidad.

## Resultado de la r4

Compilada con la grabación de uso (PGO) y para Zen 3. Recorrido fijo `fast-drive` de [VIrage 1.0.0](https://github.com/VIrage-bench/VIrage), 2560×1440, FSR Calidad, generación ×2, HDR y ray tracing, DX12. Orden r3, r4, r4, r3.

| | r3 | r4 |
| --- | --- | --- |
| FPS base, media | 36,41 · 36,40 | 37,42 · 37,35 |
| 150 km/h, 1 % más lento | 24,5 · 24,4 | 27,0 · 26,8 |
| 220 km/h, 1 % más lento | 22,2 · 22,6 | 24,4 · 24,5 |
| 150 km/h, P99 | 38,1 · 37,7 ms | 34,4 · 34,8 ms |

La media sube un 2,7 % y el 1 % más lento cerca de un 10 %. En el centro, parado casi en el sitio, no cambia (40,8 frente a 40,9 y 41,2). La calidad no se toca: es el mismo código compilado de otra forma. **Los 35 FPS se cumplen de media, no en los peores momentos.**

### Repetirlo

1. Compilar con `cargo +stable`, `--features pgo-flush` y `-C target-cpu=znver3 -C profile-generate=...`. Copiarlo como `vodka-grabar.exe`.
2. Grabar con `scripts/virage-hntr.ps1` y el recorrido `virage-reference`, o jugando con `scripts/grabar-hntr.ps1`. `LLVM_PROFILE_FILE` no debe llevar `%m`: activa la fusión y cada guardado vuelve a sumar los anteriores.
3. Unir con `llvm-profdata merge` y compilar con `-C target-cpu=znver3 -C profile-use=...`.

La grabación depende de la versión de Rust y del código. Tras cambios grandes hay que repetirla.

## Siguiente: la espera cruzada entre colas

Con `LARP_CARD_TIMES=1` y `vice-city-downtown-1`, la gráfica pasa parada 7,7 de los 25 ms del cuadro.

- **3,2 ms detrás de la cola de copias**, en una sola parada. `Host::copies_behind_tiles` hace que las copias esperen a `tiles_fence`, que se señala en la cola gráfica, con unos 18 ms de trabajo por delante. Después `Host::behind_copies` hace que la gráfica espere a esas copias. Idea: aplicar los mapas nuevos sin pasar por la cola gráfica. Riesgo: memoria física reutilizada por un cuadro en vuelo. Exige revisión visual.
- **3,3 ms sin trabajo enviado por la CPU.** `LARP_OBJECT_DIRECT=1` lo baja a 0,3, pero solo da 40,0 frente a 39,6 FPS. No se activa.
- `LARP_PRELUDE_UPLOADS=1` empeora: 37,9.

Probado y descartado: no vaciar `TableSnapshot::entries` en cada captura ahorra unos 137 MB de escrituras por cuadro según los contadores, sin cambio en FPS.

## Primeras mediciones (r3)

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

- Con un cuarto de los píxeles solo se ganan 3 FPS. Se interpretó como límite de CPU. Después se vio que limitan las dos: las listas esperan unos 18 ms en la cola gráfica y a ratos la gráfica se queda sin trabajo.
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

## Otras ideas

PengVIn tiene versiones propias para RDNA 4 de los programas de iluminación, rayos y vehículos. Ahorrarían tiempo de gráfica, que en ciudad sí limita, pero el coste está repartido entre unos 1 500 programas y el mayor cuesta 0,6 ms.

## Parpadeos en Vulkan

En agua y tierra, vistos por el usuario. Sin reproducir ni corregir.
