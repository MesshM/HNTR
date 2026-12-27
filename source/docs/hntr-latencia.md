# HNTR: interruptores de latencia y procesador

Todo nace apagado. Nada de esto está medido ni probado todavía en el juego. Las variables se pueden poner en la sección `[overrides]` de `lmb.toml`.

| Mejora | Interruptor | Valores | Sin definir |
|---|---|---|---|
| Anti-Lag 2 | `graphics.anti_lag_2` (F10, lanzador) o `LARP_ANTI_LAG_2` | `on`/`off`, `1`/`0` | apagado |
| Latencia máxima de la cadena | `LARP_MAX_FRAME_LATENCY` | `1`, `2` | como antes |
| Cuadros reales en cola con generación | `LARP_FG_REAL_AHEAD` | `1`, `2` | como antes (2) |
| Traductor: primero la más antigua | `LARP_THIN_OLDEST_FIRST` | `1` | primero la más grande |

Las barreras no tienen interruptor: el cambio da el mismo resultado que antes (hay prueba que compara los dos métodos).

## Cómo se comporta

- **Anti-Lag 2** se apaga solo cuando deja de haber partida (más de ocho imágenes presentadas sin un paso del juego, como en las pantallas de carga y algunos menús) y al quitarlo desde el menú, sin esperar; vuelve a encenderse con el siguiente paso. Las imágenes de un mismo grupo (generada y real) se marcan todas o ninguna. Con XeSS FG queda apagado.
- **`LARP_MAX_FRAME_LATENCY`:** hay una espera antes de cada imagen, de 50 ms como mucho, en el hilo que la presenta. Tras tres esperas vencidas seguidas se deja de esperar y se avisa en el registro. Comprobado contra DXGI en la RX 9060 XT con una ventana pequeña: devuelve exactamente un turno por imagen, con 1 y 2, con y sin desgarro. En el juego no está probado.
- **`LARP_FG_REAL_AHEAD=1`:** solo espera cuando se va a generar otro grupo; en pausa o en el mapa no.

## Qué mirar en el juego

- **Anti-Lag 2:** en el registro, `Anti-Lag 2 on`. Con el monitor de AMD (`Alt+Mayús+L`) la latencia debe bajar y no debe verse en gris oscuro (eso significaría que no se llama cada cuadro). Al pasar una pantalla de carga debe salir `Anti-Lag 2 off` y luego `on` al volver, una vez cada vez (en el mapa solo si el juego deja de dar pasos); si se alternan durante la conducción, está mal. Encender y apagar desde F10, dentro y fuera de partida, sin `refused` ni tirones.
- **`LARP_MAX_FRAME_LATENCY`:** en el registro, `swap chain: maximum frame latency asked for`. No debe aparecer `latency wait failed or timed out`. Probar con mapa, carga y Alt+Intro, sin pausas de imagen. Mirar `msUntilDisplayed` en PresentMon; con desgarro o VRR puede que no cambie nada.
- **`LARP_FG_REAL_AHEAD=1`:** mirar FPS base y 1 % más lento antes que la latencia: es la que más puede costar. Abrir y cerrar el mapa sin tirón.
- **`LARP_THIN_OLDEST_FIRST=1`:** en el registro, `pick=Oldest`. Comparar el tiempo de envío con `LARP_THIN_TRACE_MS`.

## Prueba de DXGI

`host::latency_tests::d3d12_dxgi_hands_one_count_back_for_each_present_on_hardware` está marcada como ignorada porque necesita la gráfica y abre una ventana un momento. Para ejecutarla, el ejecutable de pruebas tiene que pedir la misma versión de `D3D12Core.dll` que hay instalada (hoy pide 621 y la instalada es 620).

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
