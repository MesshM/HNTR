# Estabilidad: qué vigila HNTR y cómo se apaga

Casi todo viene de Suspect 3.0.1 y de los proyectos que este cita (ver `CREDITS.md`). Cada guarda conoce una sola versión del juego (Series X 1.0.2.1) y compara sus bytes antes de tocar nada. Si no coinciden, no hace nada y lo dice en el registro.

Los interruptores son variables de entorno: `=0` apaga y `=1` enciende. El registro es `larp-startup.log`; los cierres quedan en `data\<título>\crashes.log`.

## Estructuras de rayos en 1.3.0

`LARP_PTLAS` viene apagado. Con `LARP_PTLAS=1` se vuelve a pedir la actualización persistente. Solo entonces cuenta `LARP_PTLAS_REBUILD_EVERY` (30 cuadros de fábrica). En Windows la actualización antigua `LARP_RT_TL_REFIT` sigue apagada de fábrica. `LARP_RT_FAST_BUILD_TLAS` conserva su preferencia por la construcción rápida.

VIrage, HNTR 1.2.0, 30-12-2026. En una pasada de criba y otra combinada frente a cuatro bases, al apagar PTLAS el 1 % más lento pasó de 31,3 a 35,1 FPS en campo y de 32,5 a 38,3 FPS en el centro de noche. Los picos de más de 4 ms pasaron de 15–67 a 0. La pasada combinada incluye otros cambios. Estos datos no demuestran un efecto sobre los cierres.

`crashes.log` anota los valores efectivos de los interruptores `LARP_PTLAS` y `LARP_ASYNC_BLAS` (0 o 1). La disponibilidad de recursos y el tipo de trabajo determinan si se usan en un cuadro concreto.

## Encendidas: solo actúan donde el juego se cerraría o escribiría fuera de su sitio

| Qué evita | Interruptor | Al arrancar | Cuando actúa |
|---|---|---|---|
| Cierre en «Game Init»: un hilo pide memoria antes de que esté lista. Espera hasta 10 s | `LARP_POOL_WAIT` | solo avisa si no puede ponerse | `asked a frame pool before its set-up` |
| Cierre en el título: se busca el tipo de una entrada que no existe | `LARP_KIND_LOOKUP_GUARD` | `type search guard on` | solo si falta el tipo de un archivo del juego: `a pack of the game's files has no type` |
| Cierre en una misión con minijuego, y al buscar un objeto sin modelo | `LARP_SCRIPT_GUARD` | `script guard on` | `handles of a missing object skipped` |
| Cierre cuando un guion llama a un objeto que ya no existe (incluye la misión del paracaídas) | `LARP_SCRIPT_NULL` | `scripts: calls on a missing object are answered` | `on an object that is gone, answered 0` |
| Zonas llenas: la lista de objetos visibles se desborda. Lo que no cabe no se dibuja en ese cuadro | `LARP_INSTANCE_LIST_GUARD` | `guard: instance list on` | `list of visible objects is full` |
| Muchos trabajos a la vez: dos esperan el mismo aviso | `LARP_EVENT_POOL_GUARD` | `guard: event pool on` | `every place of a pool of the title was in use` |
| Cierre al salir de una pausa larga | `LARP_VEHICLE_LOD_GUARD` | `guard: vehicle distances on` | `a vehicle's list of positions was full` |
| Cierre por un interior sin medidas todavía | `LARP_INTERIOR_BOUNDS_GUARD` | `guard: interior bounds on` | `interiors without bounds passed over` |
| Cierre al preguntar por una parte que un personaje u objeto no tiene | `LARP_ENTITY_PART_GUARD` | `guard: entity parts on` | no lo dice |
| Cierre en los menús al cambiar de pantalla | `LARP_PAGE_TRANSITION_GUARD` | `guard: page transition on` | `a page moved to another screen` |
| Cierre al preguntar si está cargado «ningún modelo» | `LARP_MODEL_NONE_GUARD` | `guard: model check on` | `handle of no model` |

Si una guarda no puede ponerse, el registro dice `not placed whole`, `left out` o `not the code expected`.

Una guarda de guiones evita el cierre, pero no asegura que la misión se pueda terminar. Si se queda parada, hay que cargar una partida anterior.

## Cuando el juego se cierra de todos modos

- `LARP_CRASH_EXIT_S` (15): si el aviso de cierre del juego se queda colgado, el proceso termina a los 15 segundos. `0` lo deja como antes.
- `LARP_CRASH_MINIDUMP`: guarda `crash.dmp` junto a `crashes.log`, uno solo y de 24 MB como mucho. Contiene la lista de hilos, sus registros, las direcciones de la pila y los nombres de los módulos sin su carpeta. No guarda la memoria del juego ni variables del sistema, y no se envía a ningún sitio. Se queda en tu PC, pero puede contener datos de tu equipo: revísalo antes de compartirlo.

## Cierres de la gráfica y overclock

HNTR no arregla un overclock inestable. Dice qué falló y evita picos innecesarios. Todo va en `lmb.toml`, se aplica al reiniciar el juego y está sin probar en el juego.

| Clave | De fábrica | Qué hace |
|---|---|---|
| `[diag] gpu_crash_details` | `false` | El registro de un cierre dice en qué orden se paró cada lista, la dirección que falló, si la gráfica tenía valores de fábrica y su uso, reloj, vatios y temperatura de los últimos 10 s. Coste sin medir |
| `[display] menu_fps_limit` | `0` | Tope de FPS en la pausa y el mapa; se propone 60. El juego en marcha y las cinemáticas no cambian |
| `[diag] safe_mode` | `false` | Modo estable: lo anterior con tope de 60 en menús, 40 FPS reales como mucho, rangos indirectos comprobados (`LARP_REJECT_INDIRECT_RANGES`), y Ray Regeneration y path tracing apagados. No cambia los ajustes guardados. `LARP_SAFE_MODE=1` lo pide para una sola partida |

Siempre activo:

- El proceso sale con el motivo real de Windows (`0x887A0006` si la gráfica se colgó) y el registro lo nombra: `DXGI_ERROR_DEVICE_HUNG`.
- `logs\crashed-session` guarda el último cierre, y `crashed-session-2` a `-5` los cuatro anteriores.
- Cambiar varias veces seguidas la calidad de FSR rehace el cuadro una sola vez, un segundo después del último cambio (`LARP_UPSCALER_SETTLE_MS`; `0` lo quita).

HNTR solo lee el estado de la gráfica. No cambia nada de Adrenalin ni del registro de Windows.

## Memoria, partidas e hilos

| Qué hace | Interruptor | En el registro |
|---|---|---|
| Si otro programa (el antivirus) tiene abierta la carpeta de una partida, espera hasta 1 s | no tiene | `waited for another program to close a file` |
| La copia del lanzador no incluye partidas a medio escribir (`v<número>.new`) | no tiene | — |
| Aparta memoria por debajo de 4 GB antes de cargar mods, y la entrega ante cualquier error | no tiene | `reserved low-4GiB cushion`, `released low address space` |
| Vuelve a pedir un bloque de memoria rechazado, 5 s después | no tiene | `heaps for placed buffers are made again` |
| Vuelve a intentar una tabla de descriptores que no se pudo crear, entre 1 y 60 s después | no tiene | `host descriptor heap: made after failed tries` |
| Trazado de rayos: reconstruye una estructura que falta con memoria propia | `LARP_RT_REBUILD_SCRATCH` | `updates of missing bottom levels are built in full` |
| Olvida los datos de un hilo cerrado cuando Windows reutiliza su identificador | no tiene | — |

## Cambian la imagen, la luz o el ritmo

| Qué cambia | Interruptor | De fábrica | Recomendado |
|---|---|---|---|
| Cristales negros vistos desde debajo del agua | `LARP_WATER_GLASS` | apagado | encendido |
| Sin límite de FPS, los guiones creen que el juego va a 1.000 FPS y alargan esperas. Con esto oyen 60 | `LARP_SCRIPT_RATE` | apagado | encendido |
| Luz en varios hilos: la última parte espera a la que calcula sus datos | `LARP_LIGHTING_3WAY_SYNC` (`past46`; `none` lo quita) | `past46` | `past46` |
| Luz en varios hilos: cada parte usa su propia vista | `LARP_LIGHTING_OWN_VIEW` | apagado | encendido |
| Cuadros oscuros de 16×16 píxeles al sol | no tiene | encendido | encendido |

Los cuadros oscuros no tienen interruptor: añadirlo obligaría a rehacer toda la caché de shaders. La corrección solo rehace dos.
