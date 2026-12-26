# Rendimiento en RX 9060 XT y Ryzen 7 5700X

Único equipo que se optimiza y se prueba. Objetivo: 35 FPS base estables, para que la generación de FSR se vea fluida, sin perder calidad. Vulkan es el énfasis del proyecto. DX12 sirve de referencia.

## Resultado de la r6: subidas por la cola gráfica en Vulkan

En Vulkan con AMD, los búferes que sube cada cuadro van ahora por la cola gráfica, dentro del mismo envío (`LARP_PRELUDE_UPLOADS=all`). Antes iban por la cola de copias. DX12 no cambia. `LARP_PRELUDE_UPLOADS=0` vuelve a lo anterior.

Vulkan, sin medición de tiempos de gráfica, orden alterno:

| | r5 | r6 |
| --- | --- | --- |
| `fast-drive` 150 km/h, 1 % más lento | 23,5 · 24,5 | 25,3 · 25,6 |
| `fast-drive` 150 km/h, P99 | 39,5 · 38,1 ms | 37,3 · 37,0 ms |
| `fast-drive` 150 km/h, media | 35,2 · 35,0 | 34,8 · 34,9 |
| `fast-drive` 220 km/h, 1 % más lento | 22,1 · 21,8 | 23,0 · 23,6 |
| `fast-drive` 220 km/h, media | 33,8 · 33,6 | 33,6 · 33,6 |
| Centro, media | 37,8 · 38,0 | 37,4 · 37,5 |
| Centro, 1 % más lento | 32,0 · 32,5 | 31,5 · 32,1 |

**Es un intercambio.** Los peores momentos suben cerca de 1,5 FPS y las escenas tranquilas pierden alrededor de un 1 %. Se acepta porque el objetivo es no bajar. **Los 35 FPS siguen sin cumplirse en los peores momentos.**

Sin diferencias visibles frente a DX12 en Emerald Spring y Abismo Key.

## Qué limita en las calles densas

Tramo de 40 s, segundos 150 a 190 de `fast-drive` a 150 km/h, de noche. Vulkan y DX12 dan casi lo mismo, 33 a 34 FPS.

- **El procesador.** Están ocupados unos 13 de sus 16 hilos: 11,7 en trabajo del programa y 1,3 dentro de Windows. Ningún hilo pasa del 55 %. Los ocho hilos traductores de HNTR suman unos 2,8. El resto es sobre todo código del juego.
- **En Vulkan, además, la separación entre envíos.** Quitar las esperas a la cola de copias no quita la parada: pasa a aparecer entre envíos sin espera, 3,5 ms por cuadro. En ese controlador vkd3d-proton encadena los envíos con un semáforo.

## Probado y descartado en la r6

- **vkd3d-proton modificado** para usar una barrera en lugar de ese semáforo. Daba unos 0,7 FPS más junto con las subidas nuevas, pero **colgó la gráfica en las dos pasadas largas**. En el tramo de 40 s no fallaba. No repetir sin otro enfoque.
- **vkd3d-proton compilado para Zen 3.** Sin diferencia.
- **Interruptores**, en el tramo denso, una pasada de cada. Los controles dieron entre 33,6 y 34,1 FPS.

| Interruptor | FPS |
| --- | --- |
| `LARP_THIN_THREADS=6` | 33,8 |
| `LARP_SUBRENDER_WORKERS=6` | 34,4 |
| `LARP_THIN_BACKGROUND_MAX=3` | 32,6 |
| `LARP_SEND_AS_PREPARED=0` | 33,9 |
| `VKD3D_CONFIG=no_staggered_submit` | 33,8 |
| `VKD3D_CONFIG=single_queue` | 19,5 |

- **`LARP_OBJECT_DIRECT=1`.** Quita 16 MB de copias por cuadro y la parada no cambia (3,1 frente a 3,3 ms).
- **[FSR Ray Regeneration](hntr-ray-regeneration.md).** No existe en Vulkan y no cabe en el tiempo de gráfica.

## Resultado de la r5: FSR en Vulkan con memoria en caché

`fast-drive`, Vulkan, 2560×1440, FSR Calidad, generación ×2, HDR y ray tracing. Orden antes, ahora, ahora, antes. Mismo ejecutable. «Antes» lleva `LARP_FSR_VK_UNCACHED=1`.

| | Antes | Ahora |
| --- | --- | --- |
| FPS base, media | 31,01 · 30,94 | 34,56 · 34,67 |
| 150 km/h, P95 | 36,8 · 36,7 ms | 33,8 · 33,6 ms |
| 150 km/h, 1 % más lento | 23,4 · 23,3 | 23,5 · 24,4 |
| 220 km/h, 1 % más lento | 22,1 · 21,9 | 22,1 · 21,7 |

**La media sube un 11,7 %. Los peores momentos no cambian y siguen por debajo de 35.**

**Causa.** La biblioteca Vulkan de AMD pone los datos de FSR 4 en memoria `DEVICE_UNCACHED_AMD`, que se salta las cachés de la gráfica: 26 reservas y 285 MiB en la prueba. `larp-gpu/src/ffxvk/procedures.rs` cambia esas reservas al mismo tipo de memoria con caché. La biblioteca de DX12 ya trabaja así.

Medido sin el juego con `what_fsr_takes_of_the_card`, mediana de 40 cuadros:

| | Vulkan antes | Vulkan ahora | DX12 |
| --- | --- | --- | --- |
| Escalado 4.1.2 | 3,82 ms | 1,35 ms | 1,26 ms |
| Generación 4.0.2 | 3,76 ms | 1,89 ms | 1,85 ms |

**Imagen.** Idéntica píxel a píxel con y sin caché en las dos pruebas con imágenes sintéticas. En el juego, sin diferencias visibles frente a DX12 en Emerald Spring, Abismo Key y Port Gellhorn.

## Corrección: la parada «detrás de las copias»

La r4 decía que la gráfica paraba unos 3 ms por esperar a la cola de copias, y que la causa eran los mapas de memoria (`copies_behind_tiles`). **Era falso.** Las listas de generación de cuadros no llevaban marca de tiempo, y el informe daba su duración como espera.

| `vice-city-downtown-1`, DX12, ms por cuadro | Informe viejo | Con marca |
| --- | --- | --- |
| Parada detrás de la cola de copias | 3,04 | 0,72 |
| Generación de FSR | no aparecía | 2,31 |
| Mostrar las dos imágenes | no aparecía | 0,52 |

- La cola de copias solo espera a los mapas 0,05 veces por cuadro en `fast-drive`.
- Se probó a hacer los mapas en la propia cola de copias. La parada quedó igual (3,03 y 2,98 ms) y se retiró.

## Probado y descartado en la r5

- **Generación de cuadros en una cola de cómputo propia.** Funciona y da la misma imagen, pero la gráfica se queda esperando para mostrarla: 36,0 FPS con y sin ella en Vulkan. Retrasando la imagen 11 ms sube a 37,0 y pierde un 3 % de las generadas. Vulkan solo tiene una cola gráfica en esta tarjeta y no se puede mostrar por otra. Retirada.
- **`VKD3D_CONFIG=no_descriptor_heap`.** 31,6 frente a 31,0 FPS, una pasada de cada. Sin conclusión.
- **Quitar a FSR la protección de accesos fuera de rango** (`VK_EXT_pipeline_robustness`). Sin efecto.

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

### Otros interruptores probados con la r4

En `vice-city-downtown-1`: `LARP_OBJECT_DIRECT=1` da 40,0 frente a 39,6 FPS, y no se activa. `LARP_PRELUDE_UPLOADS=1` empeora a 37,9.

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
- La gráfica parecía parada 3,3 ms por cuadro detrás de la cola de copias. Era la generación de cuadros sin marcar (ver la corrección de la r5).
- Conduciendo, DX12 (r1) dio 33 FPS entre 7 000 y 9 000 dibujos y 29 por encima. Vulkan (r2), 27 y 27. Los recorridos no eran el mismo.

## Otras ideas

PengVIn tiene versiones propias para RDNA 4 de los programas de iluminación, rayos y vehículos. Ahorrarían tiempo de gráfica, que en ciudad sí limita, pero el coste está repartido entre unos 1 500 programas y el mayor cuesta 0,6 ms.

## Parpadeos en Vulkan

El usuario los vio en agua y tierra antes de la r5. **No reproducidos con la r5.** Dos clips continuos de unos 600 cuadros por API (mar en Abismo Key, tierra en Port Gellhorn, de día y con HDR) dan la misma cantidad de saltos bruscos en Vulkan y en DX12. No se ha corregido nada a propósito. Si vuelven, hacen falta el lugar y la hora del juego.
