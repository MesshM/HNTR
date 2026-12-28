# HNTR: interruptores de latencia y procesador

Todo nace apagado. Anti-Lag 2 y `LARP_FG_REAL_AHEAD=1` se probaron en el juego el 27-12-2026, solos y 23 minutos seguidos juntos, sin cierres ni errores. Las variables se pueden poner en la sección `[overrides]` de `lmb.toml`.

| Mejora | Interruptor | Valores | Sin definir |
|---|---|---|---|
| Anti-Lag 2 | `graphics.anti_lag_2` (F10, lanzador) o `LARP_ANTI_LAG_2` | `on`/`off`, `1`/`0` | apagado |
| Cuadros reales en cola con generación | `LARP_FG_REAL_AHEAD` | `1`, `2` | como antes (2) |

Las barreras no tienen interruptor: el cambio da el mismo resultado que antes (hay prueba que compara los dos métodos).

## Cómo se comporta

- **Anti-Lag 2** se enciende y se apaga en un solo sitio, al presentar cada imagen. Se apaga al quitarlo desde el menú, con XeSS FG y cuando deja de haber partida (más de 8 imágenes y 250 ms sin un paso del juego). El apagado espera a que no quede ninguna imagen marcada por mostrar. El registro dice el motivo: `Anti-Lag 2 off: turned off`, `no game ticks`, `XeSS frame generation`.
- **`LARP_FG_REAL_AHEAD=1`:** solo espera cuando se va a generar otro grupo; en pausa o en el mapa no.

**`LARP_MAX_FRAME_LATENCY` se ha quitado.** Con generación de cuadros exigía esperar en dos hilos, con fallos de concurrencia sin arreglo corto, y en la prueba con la RX 9060 XT esas esperas duraron 0,2 ms como mucho: con desgarro no hay cola que acortar.

**`LARP_THIN_OLDEST_FIRST` también.** Solo actuaba con `LARP_DEFER_LISTS=1`, que nace apagado, y en el juego (27-12-2026) no mejoró nada.

## Qué mirar en el juego

- **Anti-Lag 2:** en el registro, `Anti-Lag 2 on`. Con el monitor de AMD (`Alt+Mayús+L`) la latencia debe bajar y no debe verse en gris oscuro (eso significaría que no se llama cada cuadro). En una pantalla de carga debe salir `off: no game ticks` y luego `on`, una vez cada vez; si sale conduciendo, el umbral está mal. Encender y apagar desde F10, dentro y fuera de partida, sin `refused` ni tirones.
- **`LARP_FG_REAL_AHEAD=1`:** mirar FPS base y 1 % más lento antes que la latencia: es la que más puede costar. Abrir y cerrar el mapa sin tirón.

## Limitador de FPS

No se ha movido su espera a antes de leer la entrada. La espera está en el hilo que envía (`frame.rs`, evento de origen), junto a la entrega del número de cuadro, y la entrada se lee en otro hilo. Separarlas obliga a repartir el plazo entre los dos y arriesga esperar dos veces o soltar un cuadro antes de tiempo. Anti-Lag 2 ya retrasa la lectura de la entrada, que es lo que se buscaba.

## Subidas por cuadro y descriptores (revisión, sin código nuevo)

| Interruptor | Sin definir | Qué cubre |
|---|---|---|
| `LARP_OPT_COPY_BATCH` | encendido | Junta y funde las copias de subida |
| `LARP_UPLOAD_POOL` | encendido | Reutiliza la memoria de subida |
| `LARP_TABLE_MEMO` | encendido | No vuelve a copiar tablas de descriptores iguales |
| `LARP_W4_MEMO_V2` | apagado | Versión nueva de esa memoria (sustituye a la anterior) |
| `LARP_TABLE_REUSE_V3` | apagado | Reutiliza tablas enteras |
| `LARP_COPY_MEMO` | apagado | Recuerda por lista dónde está cada copia |
| `LARP_REBAR_UPLOADED` | apagado | Primer llenado directo en memoria de la gráfica (`GPU_UPLOAD`) |

- **Subidas:** ya se agrupan por envío (`host.rs`, `small_and_heap_send`: piezas, copias pequeñas y montones van en la misma lista). Juntarlas por cuadro obligaría a saber qué envío consume cada dato; no es un cambio pequeño y no se ha hecho. Para comparar con memoria directa ya existe `LARP_REBAR_UPLOADED=1`.
- **Descriptores:** lo que pide el plan ya está en `LARP_TABLE_MEMO` (encendido) y en los dos experimentos `LARP_W4_MEMO_V2` y `LARP_TABLE_REUSE_V3`. Se pueden probar sin tocar código.
