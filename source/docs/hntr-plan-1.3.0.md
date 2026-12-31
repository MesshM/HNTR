# HNTR 1.3.0: plan de rendimiento, calidad y lanzador

Escrito el 29-12-2026 sobre `331b0df` (1.2.0). **Lo que pasó con cada punto está en [Resultado](#resultado).** El resto se deja como se escribió.

**Marcas:** «comprobado» es que se ha abierto el código, el documento o la medida. «Sin medir» es que nadie lo ha medido en HNTR. Las cifras de otros proyectos son suyas y de su equipo.

- [1. Resumen](#1-resumen)
- [2. Dónde se pierden los FPS](#2-dónde-se-pierden-los-fps)
- [3. Qué se toma de cada proyecto](#3-qué-se-toma-de-cada-proyecto)
- [4. Reglas de trabajo](#4-reglas-de-trabajo)
- [5. Fases](#5-fases)
- [6. Pruebas con VIrage](#6-pruebas-con-virage) y [la prueba propia](#la-prueba-propia-hntr-completo)
- [7. Pruebas de imagen](#7-pruebas-de-imagen)
- [8. Orden y tiempo de medición](#8-orden-y-tiempo-de-medición)
- [9. Descartado](#9-descartado)
- [10. Decisiones pendientes](#10-decisiones-pendientes)
- [11. Fuentes](#11-fuentes)
- [Resultado](#resultado)

## 1. Resumen

1. **Conduciendo, lo que frena es el procesador.** En ciudad, costa y casa es la gráfica. Son dos trabajos distintos y el plan los separa.
2. **Los tramos lentos son dos sitios del mapa**, no tirones: a 5 y a 7 km del recorrido rápido.
3. **Primera apuesta para conducir:** tráfico y peatones regulables, y simulación menos frecuente de lo lejano. Los dos vienen de Bogdy V3.4.1, que usa la misma compilación del juego que HNTR.
4. **Primera pista para los cierres:** HNTR actualiza en sitio la estructura superior de rayos. Bogdy lo evita en AMD porque «puede parar la gráfica del todo».
5. **Calidad barata:** la luz indirecta estable ya está en HNTR, apagada y sin probar. Además, filtro de niebla, filtro de reflejos del agua y arreglo del espejo de Ray Regeneration.
6. **Prueba de rendimiento propia**, con multitudes, tráfico, lluvia y explosiones, que cualquiera podrá lanzar desde el lanzador.
7. **Lanzador:** el tema de vidrio está programado en su rama; falta probarlo en la ventana real y unirlo.

Objetivo: **35 FPS reales también en el 1 % más lento**. Conduciendo hay que pasar de 27,5 a 35, es decir, quitar 7,8 ms a los peores cuadros. Ningún cambio de este plan ha demostrado que lo consiga; por eso cada uno se mide solo.

## 2. Dónde se pierden los FPS

Sacado de las pasadas de la base del 29-12-2026 (VIrage 1.0.0, FSR Calidad, ×2, HDR), leídas de nuevo cuadro a cuadro.

| Recorrido | 10 % de segundos más lentos | Uso de la gráfica ahí | CPU del juego ahí | Quién frena |
|---|---|---|---|---|
| Rápido, 150 km/h | 30,3–30,8 ms | 83–84 % | 84 % | Procesador |
| Rápido, 220 km/h | 30,3–31,0 ms | 82–83 % | 82–86 % | Procesador |
| Ciudad | 25,9 ms | 96 % | 75–79 % | Gráfica |
| Costa | 24,1–24,6 ms | 97–98 % | 63 % | Gráfica |
| Casa | 25,4–25,8 ms | 97–98 % | 70 % | Gráfica |

En los segundos rápidos de esos mismos recorridos la gráfica está al 95–96 %.

**No hay tirones.** A 220 km/h no hubo ningún cuadro de más de 50 ms. El 1 % más lento son zonas pesadas:

| Kilómetro del recorrido rápido | 150 km/h: media / 1 % | 220 km/h: media / 1 % |
|---|---|---|
| 5,0 | 35,5 / 27,5 | 33,3 / 24,9 |
| 7,0 | 33,0 / 24,5 | 34,1 / 24,7 |
| Los demás | 36–45 / 28–40 | 35–44 / 26–39 |

Fallan los mismos sitios a las dos velocidades. Por tanto pesa cuánto hay en escena, no la carga de datos.

Consecuencias:

- Para conducir: menos trabajo de procesador por cuadro. Bajar rayos o resolución ahí apenas ayuda.
- Para ciudad, costa y casa: menos milisegundos de gráfica.
- Compilar shaders antes de tiempo no mejora el 1 % de VIrage. Puede quitar parones al disparar o al entrar en un sitio nuevo, y se mide aparte.

## 3. Qué se toma de cada proyecto

Rutas: `BP/` es `native/crates/bogdy-pc/` en la rama `src/engine-v3.4.1` de victory-bogdy; `PG/` es `crates/pengvin-gpu/src/` de PengVIn.

| ID | Qué | De dónde | En HNTR hoy | Para qué | Tamaño |
|---|---|---|---|---|---|
| E1 | No actualizar en sitio la estructura superior de rayos | `native/docs/PC_RENDER.md`, «Structures for rays»; `BP/src/render/rays.rs:506` | Activo: `rt/ptlas.rs` (`LARP_PTLAS`) | Estabilidad | S |
| C1 | Tráfico y peatones regulables | `BP/src/engine/crowds.rs`; direcciones en `native/crates/bogdy-game/src/hooks.rs:2523` | No está | CPU | M |
| C2 | Simulación menos frecuente de lo lejano | `BP/src/engine/fast_sim/` (20 archivos; origen, PengVIn) | No está | CPU | L |
| C3 | Copiar solo la parte escrita de nueve búferes grandes | `BP/src/render/parts.rs`, `buffers.rs` | Copia por páginas de 4 KiB (`LARP_BUFOBJ_DIRTY_UPLOAD`, `shadow.rs:4461`) | CPU | M |
| C4 | Contadores separados por hilo | `BP/src/render/apart.rs` | Compartidos | CPU | S |
| G1 | Lecturas de la gráfica por la cola de copia | `BP/src/render/beside.rs`, `submit.rs` | En la cola gráfica (`copyback/buffers.rs:495`) | Gráfica: ellos, de 0,5 ms a 25 µs en 8,4 MiB | L |
| G2 | Reparto de rayos en paralelo | `PG/d3d12x/ray_bin_offsets.comp` (`PARALLEL_TILES`) | Solo quita ramas (`stripped_gone.rs:34`) | Gráfica | M |
| G3 | Luz indirecta: una muestra en vez de cinco | `PG/d3d12x/final_gather.comp:763` (`FINAL_GATHER_FAST`) | Traducción directa (`2dc364df5d3278b8`) | Gráfica | M |
| G4 | Shaders calientes escritos a mano | `shaders/replace/` de Bogdy, de Vodka | Traducción directa; hay sitio para sustitutos (`shader_replace.rs`) | Gráfica | L |
| I1 | Luz indirecta estable | Ya en HNTR, de Beer (`shaders/steady.hlsl`) | Apagada, `LARP_GI_STEADY` | Hojas que parpadean | S |
| I2 | Filtro de niebla y humo | `BP/shaders/fog_even.hlsl`, `src/render/smooth/fog.rs` | No está | Patrón en la niebla; ellos, 0,04 ms | M |
| I3 | Filtro de reflejos del agua | `BP/shaders/water_gather.hlsl`, `src/render/smooth/water.rs`; origen, PengVIn | No está (`draw/water.rs` solo corrige tamaños) | Agua con menos ruido; ellos, 1,1 ms si todo es agua | L |
| I4 | Espejo limpio con Ray Regeneration | Documentación de AMD 1.2.1 | `denoiser.hlsl`, `denoiser.rs` | Fallo conocido del cristal | S |
| P1 | Preparar los shaders del primer disparo | `apps/bogdy/src/pipeline_list.rs:297` | `pipeline/created.rs`, `seed_pipelines.rs` | Ellos veían parones de hasta 2,6 s | M |
| P2 | Pausar la precarga tras un cuadro lento | `PG/d3d12x/objects/warm/pacing.rs` | Precarga opcional (`LARP_PSO_IDLE_HYDRATE`) | Solo si se enciende la precarga | S |
| M1 | Soltar la caché del controlador en RAM | `BP/src/system/trim.rs` | `ramtrim.rs:54` conoce `DxCache`, no `DxcCache` | RAM | S |
| R1–R3 | Menos objetos, menos hojas y menos actualizaciones en los rayos | Metro Exodus (GTC 2019), Assassin's Creed Shadows (SIGGRAPH 2025), guía de AMD | No está | Gráfica y CPU | M |
| B1–B6 | Prueba de rendimiento con acción | Banco propio de HNTR; funciones del juego, de PengVIn y VISE; arranque directo, de VIrage | Banco sin acción y sin pantalla | Que cualquiera mida su equipo | L |
| H1 | Los peores cuadros, con su causa | PengVIn, `contract/benchmark.md:175` | `medir-virage.ps1` da media y 1 % | Medir mejor | S |

**Licencia y créditos.** Los dos proyectos son GPL-3.0-o-posterior. Cada commit que porte algo añade en [`CREDITS.md`](../CREDITS.md) proyecto, autores y archivo, siguiendo la cadena de su `NOTICE.md`:

- Simulación rápida: colaboradores de PengVIn (`868b0c824a88…`), por Darner y VIctory Bogdy.
- Tráfico y peatones: Vodka, de skuza, por Darner.
- Shaders a mano: Vodka y nerofrizzy (Whiskey); los que indique la cabecera de cada archivo.
- Filtros de niebla y agua: PengVIn, por Darner.

**Por qué los ganchos sirven.** Bogdy y HNTR apuntan al mismo ejecutable: BLAKE3 `b99f876b74d4a77f…` en `bogdy-game/src/hooks.rs:1499` y en `larp-game/src/lib.rs:16`. Aun así se comprueban los bytes de cada sitio antes de tocarlo, como hacen las guardas actuales. Si uno no coincide, no se pone ninguno.

## 4. Reglas de trabajo

Mandan las de [`AGENTS.md`](../AGENTS.md). Además:

1. **Una mejora, un interruptor, un commit.** Todo nace apagado. Excepción posible: E1, si se demuestra que evita cierres.
2. **Una rama por fase** desde `integracion`: `v13-medir`, `v13-cpu`, `v13-gpu`, `v13-imagen`, `v13-estabilidad`. La del vidrio ya existe.
3. **Un ajuste con nombre va en cuatro sitios:** `crates/larp-settings-core/src/registry.rs`, `launcher/crates/larp-settings-core/src/registry.rs`, y `textos.rs` y `secciones.rs` de `launcher-hntr/src-tauri/src`. Mientras se prueba basta con la variable `LARP_…`; el ajuste se crea cuando la mejora ha pasado.
4. **Shaders.** `v_mac` y `v_mad` siguen siendo `Mul` y `Add` separados. PengVIn usa `fma`: al portar hay que deshacerlo donde el original no fusiona. Los sustitutos entran por `shader_replace.rs`, sin tocar el traductor, para no obligar a preparar todo otra vez.
5. **Compilar** en `C:\Games\HNTR\build`, nunca mientras se mide, y borrarlo al acabar.
6. **Revisión** con Astra de cada rama antes de unir, contrastada con el código.
7. **Copia de la 1.2.0** (programa, ajustes y partidas) antes de instalar nada.
8. Nada se sube a GitHub sin que lo pidas.

## 5. Fases

### Fase 0. Medir mejor (sin cambiar el juego)

| Paso | Qué se hace | Terminado cuando |
|---|---|---|
| 0.1 | `scripts/medir-virage.ps1` acepta `env.VARIABLE=valor`, `raw.`, `ui.` y `diag.`. Ya está escrito en el guion de la ronda anterior (`medir-12.ps1`, líneas 130 a 160). Hoy el guion público solo acepta `[graphics]` y borra las `LARP_*` | Una pasada con `env.LARP_PTLAS=0` lo refleja en `larp-startup.log` |
| 0.2 | El resultado añade, por zona: % de cuadros por encima de 28,57 ms, p99,9, los diez peores con su posición, uso de gráfica y CPU en el 10 % de segundos más lentos | Reproduce las tablas del apartado 2 con las pasadas guardadas |
| 0.3 | Recorridos propios `hntr-escenas` y `hntr-densa`, que crea [`scripts/crear-recorridos.ps1`](../scripts/crear-recorridos.ps1). **Escritos** y aceptados por el lector de VIrage; falta volarlos | La cámara no atraviesa nada a la vista en las cinco escenas, y en tres pasadas el 1 % de cada una varía 0,5 FPS como mucho |
| 0.4 | Reparto del tiempo: una pasada con `LARP_CARD_TIMES=1` (gráfica por pase) y otra con `LARP_PHASE_TIMING=1` y `LARP_LIGHTING_PROF=1` (procesador por fase), en `hntr-escenas` | Hay una lista, por escena, de los 15 pases y las 10 fases que más cuestan, en ms |

Los medidores cuestan tiempo: las pasadas de 0.4 no dan FPS válidos.

**0.4 manda sobre el orden de lo que sigue.** Si un pase del plan no está entre los 15 primeros, baja al final.

### Fase 1. Lo que ya está y solo hay que probar

Sin compilar nada: se hace con la 1.2.0 instalada, en cuanto esté 0.1.

| Prueba | Variables | Qué puede dar | Vigilar |
|---|---|---|---|
| **1.1 Estructura superior sin actualizar en sitio (E1)** | `LARP_PTLAS=0` | Quitar una posible causa de los cierres `0x887A0006` | Coste en ms de construirla entera cada cuadro |
| 1.2 Luz indirecta estable (I1) | `LARP_GI_STEADY=1` | Hojas y sombras nuevas sin parpadeo | Estelas; coste del pase `34fb51b8a0312e82` |
| 1.3 Estructuras dinámicas en cola aparte | `LARP_ASYNC_BLAS=1` + `LARP_GUT_DYN_COMPACTION=1` | ms de gráfica en ciudad. Conduciendo no se espera nada | Cierres; que se solape de verdad |
| 1.4 Envío de listas | `LARP_ECL_COALESCE`, `LARP_SENDPREP`, `LARP_SUBMIT_POST_OFFLOAD`, `LARP_SUBMIT_SPARE_PREFILL`, `LARP_HOST_OFFLOCK_PREP`, de una en una | CPU | Orden de los envíos |
| 1.5 Barreras | `LARP_DEEP_BARRIERS`, `LARP_COPY_BATCH_BARRIERS`, `LARP_BARRIERS_SORTED_RT`, de una en una | Gráfica | Corrupción de imagen |
| 1.6 Búsquedas y contadores | `LARP_SHADOW_FAST_LOOKUP=1`, `LARP_WHOLE_ATOMIC=1`, `LARP_ASYNC_METER=1` | CPU | — |
| 1.7 Estructura superior pensada para trazar | `LARP_PTLAS=0` + `LARP_RT_FAST_BUILD_TLAS=0` | Trazado algo más rápido en ciudad | Construirla cuesta más |
| 1.8 Compactar las estructuras propias | `LARP_RT_OWN_COMPACTION=1` | Menos memoria de vídeo | Las fuentes no coinciden: NVIDIA habla de hasta un 50 % menos; RDNA 4 ya comprime. Se mira en ciudad |

Están apagados porque sus autores no los dieron por buenos en todos los equipos. Ninguno consta como medido en las notas de HNTR.

**Criba:** una pasada de `hntr-escenas` por prueba. Pasa a tres pasadas solo lo que mejore más que la variación.

**Sobre 1.1.** Se decide así:

- **A favor:** la guía de RDNA de AMD pide reconstruirla en cada cuadro, y Bogdy no la actualiza nunca en AMD.
- Si cuesta menos de un 1 % de media y de 1 % más lento, `LARP_PTLAS` queda apagado de fábrica en la 1.3.0, como guarda de estabilidad.
- Si cuesta más, se prueba `LARP_PTLAS_REBUILD_EVERY` y se ofrece dentro del modo estable.
- En los dos casos, el registro de un cierre dirá si estaba activo. **No se puede afirmar que arregle el cierre:** ocurrió una vez y nadie lo ha repetido.

### Fase 2. Procesador: conducir

#### 2.1 Tráfico y peatones (C1)

- **Cómo funciona:** cinco funciones del juego dicen cuánta gente y cuántos coches quiere; se multiplica su respuesta.
- **Pasos:**
  1. Añadir `Population` a `crates/larp-game/src/hooks.rs` con las cinco direcciones y sus primeros bytes.
  2. Módulo nuevo `apps/larp/src/native/population.rs` con los multiplicadores, instalado desde `native/hooks.rs`.
  3. Dos valores separados, `LARP_TRAFFIC_DENSITY` y `LARP_PED_DENSITY`, de 0,5 a 1. De fábrica, 1.
  4. Si pasa: ajustes `traffic_density` y `crowd_density` en Gráficos, con 100, 90, 75 y 50 %.
- **Pruebas automáticas:** la suya de multiplicadores, y una que rechace el conjunto si cambia un byte de cualquiera de los cinco sitios.
- **VIrage:** 100/100, 75/100, 100/75 y 75/75 (tráfico/peatones).
- **Referencia:** Bogdy midió 38,4 → 39,9 FPS de media con 75/75, una pasada, RX 9060 XT con Ryzen 5 3600X y sin generación.
- **Se acepta si** el 1 % de la escena 5 sube 1 FPS o más y la calle no se ve vacía. **Se descarta si** aparecen o desaparecen coches de golpe, o falla una misión.
- **Se dice claro en el lanzador:** cambia lo que hay en la calle. No es gratis.

#### 2.2 Simulación menos frecuente de lo lejano (C2)

- **Cómo funciona:** lo que está lejos o fuera de la vista se calcula 30, 20, 15, 12 o 7,5 veces por segundo en vez de en cada cuadro. Lo cercano, el combate y lo que miras no cambian.
- **Pasos, cada uno en su commit:**
  1. `fast_sim/mod.rs`: el plan de sitios que se comprueba entero antes de escribir. Un sitio que ya toque HNTR hace fallar el plan.
  2. `entity_rates` con `periods`, `steady`, `viewed`, `fighting` y `keep_close`.
  3. Peatones (`crowd`), coches aparcados (`parked`) y lejanos (`distant`).
  4. Trabajos de simulación (`simulation/`), con el arreglo del reloj de sonido (`passes/sound.rs`).
- **Interruptor:** `LARP_FAST_SIM`; después, ajuste `fast_simulation`. Vale desde el siguiente arranque.
- **Pruebas automáticas:** las de Bogdy, y una que compare sus sitios con todos los ganchos de HNTR para que no se pisen.
- **VIrage:** `hntr-escenas` y, para afinar, `hntr-densa`. La cámara vuela, así que **no prueba la conducta**.
- **Prueba a mano, obligatoria:** 45 minutos con persecución, tiroteo, atropello, conversación, minijuego y una misión de coche.
- **Se acepta si** el 1 % de la escena 5 sube 1 FPS o más y la prueba a mano no enseña nada raro. **Se descarta si** hay saltos de animación a la vista, IA lenta, choques extraños o sonido desfasado.
- **Riesgo:** el más alto del plan. Va detrás de 2.1.

#### 2.3 Búferes grandes (C3) y contadores (C4)

- **C3, primero contar:** cuántos de los nueve búferes acaba copiando HNTR enteros, porque su copia por páginas pasa a completa con el 75 % modificado (`shadow.rs:4492`). Si es menos de 3 MiB por cuadro, se deja.
- **C3, después:** `LARP_BUFFER_PREFIX=check` copia todo y compara lo que se habría dejado fuera. Con una sola diferencia se descarta. Luego `=1`.
- **C4:** `Apart` en los contadores que 0.4 señale como disputados. Es pequeño y no cambia la imagen.
- **Se aceptan si** bajan el tiempo de procesador del cuadro 0,3 ms o más.

### Fase 3. Gráfica: ciudad, costa y casa

El orden sale de 0.4. El pase con más milisegundos va primero.

#### 3.1 Lecturas por la cola de copia (G1)

- **Hoy:** al final del cuadro, la cola gráfica copia a la memoria del PC las texturas que lee el juego (exposición, puntero, mapa).
- **Pasos:** copiar dentro de la gráfica a un búfer propio (de 4 a 24 MiB, y si no cabe, como ahora); la cola de copia lo lleva al PC mientras se dibuja el siguiente. El cuadro no cuenta como terminado hasta que llega. Archivos: `copyback/buffers.rs`, `copyback.rs`, `host.rs`.
- **Interruptor:** `LARP_ASYNC_READBACK`.
- **Antes de programar:** ver en 0.4 cuánto cuesta esa copia en HNTR. Con menos de 0,2 ms no se hace.
- **Vigilar:** exposición que late, mapa y fotos del teléfono. No es la cola que se descartó para la generación de cuadros: aquí no se generan cuadros.

#### 3.2 Reparto de rayos en paralelo (G2)

- **Qué es:** el pase que ordena los rayos trata 64 zonas una detrás de otra. La versión de PengVIn para RDNA 3 y 4 usa 512 hilos y ocho grupos a la vez.
- **Pasos:** localizar el programa equivalente (`9d1d228b02e56a96` y `2809db6c31de483d` son los suyos en HNTR; PengVIn lo reconoce por otra firma, `dfd3007e`); escribirlo en HLSL con operaciones de grupo; entrar por `shader_replace.rs`.
- **Interruptor:** `LARP_RT_PARALLEL_BINS`.
- **Prueba automática en la gráfica:** las listas y los contadores salen idénticos al original con entradas al azar, vacías y llenas.
- **Se descarta** con una sola diferencia, o si el cuadro completo no baja 0,1 ms.

#### 3.3 Luz indirecta más barata (G3) y shaders a mano (G4)

- **G3:** solo el cambio de cinco muestras a una, en `2dc364df5d3278b8`. Cambia la imagen: se compara en esquinas, bajo los coches y en vegetación. `LARP_GI_ONE_BENT`.
- **G4:** Bogdy trae sustitutos para los pases que más se repiten. Sus cabeceras dan 0,16 a 0,28 ms por pase en NVIDIA. El controlador de AMD ya optimiza mucho, así que la ganancia aquí es una incógnita.
  1. Elegir los tres pases más caros de 0.4 que tengan sustituto.
  2. Banco en la gráfica: el traducido frente al escrito a mano, mismas entradas, tiempo y diferencia de imagen.
  3. Se porta solo si gana 0,1 ms o más y la imagen es igual.

#### 3.4 Rayos

Primero, contar: una pasada con `LARP_RT_TELEMETRY=1` en `hntr-escenas` dice cuántos objetos entran en la estructura superior y cuántas estructuras se rehacen por cuadro. Sin ese número no se programa nada de esto.

| Paso | Qué se hace | Por qué puede servir | Cuidado con |
|---|---|---|---|
| R1. Dejar fuera de los rayos lo lejano y diminuto | El shader que ya repasa cada objeto (`INSTANCES_PTLAS`, `rt/ptlas.rs:42`, y su versión normal) le quita la máscara si pasa de una distancia y ocupa menos de un ángulo. `LARP_RT_CULL` | Metro Exodus pasaba de más de 100.000 objetos a menos de 5.000 | Un edificio lejano también tapa el cielo: sin él puede entrar luz donde no toca. Solo objetos pequeños |
| R2. Tope a las hojas que cruza un rayo | Hoy un rayo mira hasta 4.095 candidatos (`RAY_QUERY_PROCEED_CAP`, `rayquery.rs:39`). Probar 4 y 8 | Ubisoft midió un 90 % del coste con 4, en una gráfica NVIDIA | Da más sombra de la debida. Está en el traductor: **obliga a preparar los shaders otra vez**. Se prueba primero con un sustituto de un solo pase |
| R3. Presupuesto para lo que se mueve | Repartir las actualizaciones de personajes y coches lejanos entre varios cuadros, y rehacerlas enteras cada cierto tiempo | Quita trabajo al procesador y a la gráfica. Metro Exodus y Unreal lo hacen | Reflejos de coches con uno o dos cuadros de retraso |
| R4. Preparar estructuras en otro hilo | Sacar `record_jobs` (`rt.rs:6555`) y `rehydrated` (`rt.rs:5367`) del hilo que llama | Procesador, conduciendo | Solo si 0.4 dice que pasan de 0,5 ms por cuadro |
| R5. Registros por hilo | Con el analizador de AMD (RGP), ver los tres pases de rayos más caros. Hasta 96 registros caben 16 grupos por unidad | Más rayos a la vez | Solo en shaders sustituidos |

- **Se acepta** cada uno con las reglas del apartado 6, y además en `rt_quality=quality` y `ultra`, que es donde más pesa.
- **Si R1 a R3 bajan el coste de Ultra** (hoy, −17 % en el 1 % más lento), se vuelve a medir y se cambia su aviso en el lanzador.
- **Lo que ya está bien y no se toca:** estructuras fijas pensadas para trazar, construcción en paralelo, rayos dentro de shaders de cálculo y tareas indirectas sin partir (`LARP_INDIRECT_NOSPLIT`, encendido).

### Fase 4. Calidad de imagen

#### 4.1 Luz indirecta estable (I1)

Se prueba en 1.2. Es la mejor candidata para los árboles que parpadeaban: guarda ocho cuadros de luz y, cuando una hoja pierde su historial, busca en los puntos de alrededor. Bogdy describe el mismo defecto, de noche y con farolas.

- **Prueba:** ráfagas de cuadros seguidos en `arboles-emerald` y `arboles-gellhorn`, de noche, con y sin ella.
- **Si pasa:** ajuste «Luz indirecta estable» en Iluminación y rayos.

#### 4.2 Espejo de Ray Regeneration (I4)

- **Fallo:** la ventana reflejada en el cristal de un cuadro sale apagada, violeta y con bordes rotos.
- **Comprobado:** HNTR nunca fija `MAX_RADIANCE` ni `RADIANCE_CLIP_STD_K` (`denoiser.rs:718` solo cambia el umbral de desoclusión), y `finish` escribe la salida de AMD en todos los píxeles, también en los de espejo.
- **Hipótesis:** AMD recorta la luz muy fuerte de la ventana. Un espejo casi perfecto no tiene ruido que quitar, así que filtrarlo solo puede estropearlo.
- **Pasos:**
  1. Leer del filtro los dos valores de fábrica y escribirlos en el registro.
  2. Prueba en la gráfica: suelo casi espejo con un rectángulo 10, 100 y 1000 veces más brillante, quieto y en movimiento.
  3. En `finish` (`denoiser.hlsl`): por debajo de 0,04 de rugosidad, el rayo original; de 0,04 a 0,12, mezcla. Interruptor `LARP_RR_MIRROR_RAW`.
  4. Solo si no basta, subir los dos valores.
- **Se acepta si** la ventana sale como con el filtro del juego y ningún otro reflejo gana ruido.
- **No baja el coste** (4 a 5,4 ms): sigue siendo una opción.

#### 4.3 Niebla y humo (I2)

- Dos pasadas cortas detrás de `db967f7b25eba39a`, `e1a4af1d3785a7ab` y `982f3cccd5c04294`. Solo cambian la imagen que sigue, no la que se guarda para el cuadro siguiente.
- `LARP_FOG_SMOOTH`. Coste según ellos: 0,04 ms a 1440p, en su banco. **Ellos no lo han mirado en el juego.**
- Prueba: niebla al amanecer, humo de escape y faros de noche. Fuera si borra detalle o pasa de 0,1 ms.

#### 4.4 Reflejos del agua (I3)

- Detrás de `9a33a94e28209a2f`: cada punto junta los rayos vecinos que encajan con la inclinación de su ola, y su propia luz anterior.
- `LARP_WATER_SMOOTH`. Dos texturas propias de 8 bytes por punto. No se combina con Ray Regeneration.
- Prueba: costa y puerto, de día y de noche, y barca en marcha. Fuera si deja estelas o cuesta más de 0,5 ms en la costa.
- Va al final: es grande y en la costa manda la gráfica.

#### 4.5 Entradas de FSR

- Una sesión con `LARP_FSR_AUDIT=1` girando la cámara, conduciendo y con lluvia. Cierra lo que `hntr-fsr-y-ray-regeneration.md` deja «sin demostrar»: los vectores de movimiento.
- Comprobar que el desplazamiento de detalle de las texturas es −1,58 en Calidad, como pide AMD.
- Solo si sale un error se cambia algo.

### Fase 5. Parones, memoria y cierres

| Paso | Qué se hace | Se acepta si |
|---|---|---|
| 5.1 Primer disparo (P1) | Mirar en `play.log` cuántos shaders se crean al disparar por primera vez en HNTR. Si hay, derivar esas variantes en `pipeline/created.rs` (primer destino solo y profundidad de 16 bits). `LARP_PREWARM_SHOT` | El primer disparo no pasa de 50 ms y la preparación no crece más de un 5 % |
| 5.2 Caché del controlador (M1) | Añadir `AMD\DxcCache` a `ramtrim.rs`. `LARP_TRIM_DXC` | Baja la RAM tras 30 min sin empeorar el 1 % |
| 5.3 Registro de cierres | Anotar si `LARP_PTLAS` y `LARP_ASYNC_BLAS` estaban activos | Sale en `crashes.log` |
| 5.4 Precarga con pausa (P2) | Solo si `LARP_PSO_IDLE_HYDRATE=1` mejora la primera visita a un sitio | Menos parones en la primera visita, sin más RAM que la que tenía |

El primer disparo no lo cubre VIrage: se mira a mano, con la caché fría y caliente.

### Fase 6. Lanzador

1. **Unir el tema de vidrio** (`claude/v13-glass-902882`): 22 archivos, solo en `launcher-hntr/src`, sin dependencias nuevas.
2. **Probarlo en `HNTR.exe`**, que es lo que falta: animaciones a velocidad real, Windows al 100 y al 150 %, pantalla con HDR, uso de la gráfica con la ventana quieta (menos del 3 %) y minimizada (0 %).
3. **Con el juego en marcha no puede costar FPS:** tres pasadas de `hntr-corta` con el lanzador abierto detrás y tres sin él.
4. **Ajustes nuevos**, solo los que hayan pasado: tráfico, peatones, simulación, luz estable, niebla.
5. **Tres ideas de Bogdy:** botón «Restablecer todo», una copia de las partidas por día de juego (las siete últimas) y un aviso claro cuando el antivirus bloquea un archivo.
6. **Capturas** nuevas para el README.

### Fase 6 bis. La prueba de rendimiento en el lanzador

**Para el usuario:** abre **Rendimiento**, pulsa **Empezar prueba**, el juego se abre solo, hace el recorrido y se cierra, y al volver ve sus resultados. Sin instalar VIrage ni nada más.

| Paso | Qué se hace | Terminado cuando |
|---|---|---|
| B1. Acción en el banco propio | Multitudes, tráfico, explosiones y clima en `apps/larp/src/bench_route.rs`, y la ruta `hntr-completo`. **Programado** en `claude/v13-benchmark`: pasan sus pruebas automáticas y se ha comprobado en el ejecutable que las siete funciones del juego son esas. Falta verlo en el juego | Las siete escenas se ven bien y ninguna cierra el juego en tres pasadas |
| B2. Resultados en archivo | Al acabar, `benchmarks\<fecha>\resultado.json` dentro de la carpeta de HNTR: por escena, media, 1 % más lento, 0,1 % más lento, peor cuadro, uso de gráfica y procesador, memoria de vídeo y RAM; y los tiempos de cada cuadro en `cuadros.csv`. Variable `LARP_BENCH_RESULT` | Sus cifras coinciden con las de VIrage en el mismo recorrido, con un 1 % de diferencia como mucho |
| B3. Entrar y salir solo | Hoy el banco espera a que alguien cargue una partida. Hay que entrar directo en una partida nueva, sin menús ni vídeos, y cerrar al terminar. VIrage lo hace en esta misma versión del juego con once cambios comprobados byte a byte (`crates/asi/src/boot.rs`, GPL-3.0-o-posterior) | Del botón a la primera escena sin tocar nada |
| B4. No tocar nada tuyo | Carpeta de datos aparte y copia de `lmb.toml`, como hace `medir-virage.ps1`. Las partidas y los ajustes no se abren para escribir | La carpeta `saves` queda idéntica, comprobado con sus huellas |
| B5. Órdenes del lanzador | En `launcher-hntr/src-tauri/src`: `empezar_prueba`, `estado_prueba`, `cancelar_prueba`, `listar_pruebas` y `borrar_prueba`. Se abre con `play_with_vars` (`launcher/apps/larp-launcher/src/launch.rs:1144`), igual que el modo estable | Pruebas con una carpeta de ejemplo: completa, cortada y cancelada |
| B6. Sección **Rendimiento** | Lo de abajo, con los componentes de vidrio nuevos | Funciona con teclado, en los dos temas y a 820×560 |

**La pantalla**

- **Antes:** qué va a pasar, cuánto dura (unos 7 minutos), que no toques el PC, y el aviso de que hay explosiones y luces que destellan. Botón **Empezar prueba**. Si falta preparar el juego o está abierto, lo dice.
- **Durante:** escena en curso, barra de avance y **Cancelar**.
- **Después:** los FPS reales medios y el 1 % más lento en grande; una fila por escena con su barra y una marca en los 35 FPS; y una frase clara, por ejemplo «Tu punto débil es la ciudad: ahí manda el procesador».
- **Historial:** las pruebas guardadas, con fecha, versión y ajustes. Se eligen dos y se ve la diferencia por escena.
- **Compartir:** botón para copiar un resumen en texto, sin nombre de usuario ni rutas. No se envía nada a ningún sitio.

**Reglas**

1. Los FPS generados se enseñan aparte y nunca como la cifra principal.
2. Una diferencia menor que la variación entre pasadas se muestra como «igual».
3. No hay puntuación única: esconde si frena la gráfica o el procesador.
4. Si la prueba se corta, el juego se cierra o la ventana pierde el foco, el resultado sale como no válido y dice por qué.
5. La versión de la ruta (`hntr_completo_v1`) va en el resultado. Si la ruta cambia, no se compara con las anteriores.

**Orden:** B1 → B3 → B2 → B4 → B5 → B6. B3 es el paso con más riesgo: toca el arranque del juego. Si no saliera, la primera versión pediría cargar una partida y empezaría sola a partir de ahí.

### Fase 7. Unir y publicar

1. Unir por orden: medir, estabilidad, CPU, gráfica, imagen, lanzador.
2. Pruebas automáticas completas frente a `main`, por módulos.
3. Copia de la 1.2.0, instalar y serie final (apartado 8).
4. Media hora seguida sin cierres, y tu prueba a mano: conducir, andar, guardar y cargar.
5. Encender de fábrica solo lo que cumpla el apartado 6.
6. Versión 1.3.0 en los archivos del lanzador, README con lo que se añade, [mediciones](hntr-mediciones.md) con las cifras.
7. Publicar cuando lo digas.

## 6. Pruebas con VIrage

### El recorrido principal: `hntr-escenas`

Sigue la idea de las pruebas que traen algunos juegos: varias escenas cortas y muy distintas, y un final largo que llega volando bajo y se mete en la ciudad. Todo en un solo arranque del juego.

| Escena | Dura | Hora y clima | Qué exige |
|---|---|---|---|
| 1. Costa | 25 s | 7 h, sol bajo | Agua, reflejos y horizonte |
| 2. Campo | 30 s | 17 h, nublado; a la mitad entra la niebla | Vegetación, árboles y niebla |
| 3. Centro | 30 s | 22 h, despejado | Luces, escaparates y gente |
| 4. Interior | 46 s | 12 h | Luz rebotada, cristales y espejos |
| 5. Ciudad | 194 s | 12 h; a las 1:49, 19 h; a las 2:15, 22 h | Vuelo rasante a 200 km/h, bajada y calle a unos 3 m por encima de la cámara del coche grabado, a 126 km/h, con tres giros de cámara |

- La escena 5 usa el camino de la conducción rápida de VIrage y pasa por los km 5 y 7, **los dos sitios que más cuestan**: el primero de día y el segundo de noche, como en el original. Los giros de cámara caen fuera de ellos para poder compararlos.
- **Cada escena se juzga por separado.** La media de las cinco no dice nada: mezcla sitios que frenan por causas distintas. La 5 es la del procesador; las otras cuatro, las de la gráfica.
- **Sin acción a propósito:** VIrage solo mueve la cámara, y su formato solo admite sol, nublado y niebla. Lo demás está en [la prueba propia](#la-prueba-propia-hntr-completo).
- Los caminos salen de los archivos de VIrage (GPL-3.0-o-posterior), que no se modifican. Se crean fuera del repositorio.

```powershell
./scripts/crear-recorridos.ps1 -Virage D:\virage -Destino D:\bench\tracks
```

### La prueba propia: `hntr-completo`

El motor ya traía un banco de pruebas con cámara fija, hora y clima. Se le han añadido tres órdenes: gente, tráfico (hasta tres veces lo normal) y explosiones. Esta es la que irá en el lanzador.

| Escena | Dura | Qué hay |
|---|---|---|
| 1. Costa al amanecer | 25 s | Agua, reflejos y horizonte |
| 2. Campo con niebla | 25 s | Vegetación; la niebla entra a los 9 s |
| 3. Multitud a mediodía | 30 s | Calle del centro con el triple de gente y el doble de tráfico |
| 4. Multitud de noche con lluvia | 24 s | Neones, suelo mojado y el triple de gente |
| 5. Espejos con tormenta | 10 s | Escaparates y reflejos |
| 6. Interior | 46 s | Luz rebotada, cristales y espejos |
| 7. Persecución | 194 s | Vuelo rasante, bajada y ciudad a ras de calle; de día, atardecer y noche con lluvia; doble de gente, 2,5 veces el tráfico y 14 explosiones, la última de un camión cisterna |

Unos 7 minutos con las esperas. Las explosiones caen fuera de los km 5 y 7, para que se vea lo que esos sitios cuestan por sí solos.

**Qué falta por saber**, y solo se ve en el juego:

- Si el triple de gente se ve de verdad apretado. La densidad es la del propio juego, que puede tener su propio tope. Si se queda corta, el segundo paso es crear personajes uno a uno en el sitio; es más delicado, porque usa tareas internas del juego.
- Si las explosiones quedan a la altura de la calle.
- Cuánto varía. La gente, los coches y los daños no salen iguales dos veces.

**Cuál se usa para qué**

| | `hntr-escenas` (VIrage) | `hntr-completo` (propia) |
|---|---|---|
| Sirve para | Decidir si una mejora entra | Ver el peor caso y que cada usuario mida su equipo |
| Por qué | Sin acción, se repite mejor | Lo enseña todo |
| Necesita | VIrage | Nada |

En la fase 7, `hntr-completo` se pasa también con la 1.2.0 más este banco, para tener el antes y el después.

### Todos los recorridos

| Recorrido | Qué cubre | Dura | Para |
|---|---|---|---|
| **`hntr-escenas`** (nuevo) | Las cinco escenas | Unos 7 min (calculado) | Criba y decisión |
| **`hntr-completo`** (nuevo, propia) | Siete escenas con acción | Unos 7 min (calculado) | Peor caso y lanzador |
| `hntr-densa` (nuevo) | Km 4,5 a 7,5, a 150 km/h | Unos 2 min (calculado) | Repetir muchas veces un cambio de procesador |
| `hntr-corta` | Ciudad, costa y casa | 3 min 40 s | Comparar con las cifras de la 1.2.0 |
| `rapida` | Conducción a 150 y 220 km/h | 6 min 35 s | Lo mismo |
| `larga` | Todo seguido | 34 min | Estabilidad y memoria |

Las cifras de `hntr-escenas` no se pueden comparar con las publicadas de la 1.2.0: son otros sitios, horas y alturas. Por eso la serie final incluye también `hntr-corta` y `rapida`, y la base nueva se mide con la 1.2.0 antes de cambiar nada.

### Cómo se mide

**Cómo se lanza**, con HNTR cerrado y desde `source`:

```powershell
$t = 'D:\bench\tracks'
./scripts/medir-virage.ps1 -HntrDir C:\Games\HNTR -Virage D:\virage\virage.exe -OutDir D:\bench\v13 -Pasadas @("base-1|$t\hntr-escenas.toml|", "ptlas-1|$t\hntr-escenas.toml|env.LARP_PTLAS=0", "base-2|$t\hntr-escenas.toml|", "ptlas-2|$t\hntr-escenas.toml|env.LARP_PTLAS=0")
```

Las claves `env.` necesitan el paso 0.1.

**Reglas**

1. Base y opción alternadas, en la misma tanda y con el mismo programa. Una base de otro día no vale.
2. Criba: una pasada. Decisión: tres de base y tres de opción. Ninguna escena puede empeorar más que su variación.
3. Solo FPS reales. Los generados se anotan aparte.
4. Pasada no válida, fuera; se repite una vez.
5. Nada de compilar, ni Codex, ni otros chats trabajando mientras se mide.
6. Se anota: fecha, commit, controlador, variables, recorrido, pasadas, media, 1 %, p99, p99,9, % de cuadros por encima de 28,57 ms, vídeo y RAM.

**Cuánto es una mejora.** Lo que varió la base el 29-12: 43,1–43,2 de media y 33,6–34,2 de 1 % en `hntr-corta` (seis pasadas); 38,3–38,6 y 27,2–27,7 en `rapida` (dos). La de `hntr-escenas` se saca en T0, escena por escena.

| Resultado | Qué se hace |
|---|---|
| El 1 % sube 1 FPS o más, o la media un 1 % o más, y los rangos de las pasadas no se tocan | Se acepta; se puede encender de fábrica si la imagen no cambia |
| Mejora menor, o los rangos se tocan | Se queda apagado. No se anuncia |
| Algo empeora más que la variación | Fuera |
| La imagen cambia | Nunca se enciende de fábrica sin tu visto bueno |

**Lo que VIrage no ve:** conducir de verdad, IA, misiones, disparos, menús y guardar. Cada mejora que toque la simulación lleva además su prueba a mano.

## 7. Pruebas de imagen

1. Mismos sitios, hora y clima, con y sin el cambio, captura del motor a 2560×1440 con HDR apagado.
2. Sitios: terrario, salón y cuadro de la casa; palmeras y camino a las 12 y a las 17 h; árboles de noche con farolas; costa y puerto; calle del km 5 y del km 7.
3. Para parpadeos, 60 cuadros seguidos con la cámara quieta. Se mide cuánto cambia la luz de cada píxel de un cuadro al siguiente.
4. Para diferencias, [FLIP](https://github.com/NVlabs/flip) (licencia BSD-3), además de mirar los recortes a tamaño real.
5. Un cambio de imagen se enseña siempre en pareja: antes y después.

## 8. Orden y tiempo de medición

| Tanda | Qué | Pasadas | PC ocupado |
|---|---|---|---|
| T0 | Recorrido nuevo con la 1.2.0 y pasos 0.1 a 0.4 | 3 escenas, 3 densa y 2 de reparto | 45 min |
| T1 | Criba de la fase 1: 16 pruebas y 4 bases | 20 escenas | 2 h 20 min |
| T2 | Decisión de lo que pase (hasta 4) | 3+3 escenas cada una | 2 h 45 min |
| T3 | Tráfico y simulación | 5 combinaciones × 3 escenas | 1 h 45 min |
| T4 | Gráfica e imagen | Según 0.4 | 1 h 30 min |
| T5 | Serie final con los recorridos viejos y el nuevo, 34 min seguidos y lanzador abierto | Todo junto | 2 h 30 min |

Son unas 12 horas de PC sin tocar, repartibles en noches. Son cálculos, sin contar repeticiones.

Se programa en este orden: fase 0 → fase 1 → 2.1 → 4.2 y 5.3 → 2.2 → lo que diga 0.4 de la fase 3 → 4.3 → resto. El lanzador va en paralelo, porque no toca el motor. B1 se prueba en T0, y B2 a B6 van después de la fase 1.

## 9. Descartado

| Idea | Origen | Por qué no |
|---|---|---|
| Cambiar al motor nativo de Bogdy | Bogdy | Es otro programa. HNTR perdería sus guardas, ajustes y pruebas |
| Bogdy FG ×3 y ×4 | Bogdy | Sin pruebas publicadas con HDR ni conduciendo. MVFG ya dejó fantasmas |
| Red neuronal DLSSNR-AMD | PengVIn | Usa pesos propietarios de NVIDIA |
| Refuerzo de sombras del sol | PengVIn | Sus imágenes son de exteriores; no aclaran el cristal rosa ni el salón oscuro |
| Reordenar rayos (SER) y micromapas (OMM) | DirectX | Microsoft (febrero de 2026): la RX 9000 acepta SER pero no reordena, y no figura entre las que tienen OMM |
| NVIDIA NRD | Web | Su licencia prohíbe que quede bajo una licencia abierta (apartado e); HNTR es GPL |
| Estructura superior por partes (DXR 1.2) | DirectX | En pruebas: necesita el modo de desarrollador de Windows y un controlador previo. Se mira cuando sea estable |
| Trazar medio tablero con Ray Regeneration | AMD | Ahorra rayos, y en HNTR trazar apenas cuesta: el coste es del filtro |
| Recortar rayos por rugosidad para abaratar Ray Regeneration | SIGGRAPH 2025 | Lo mismo |
| Recorte agresivo de memoria de vídeo | Bogdy | Pensado para tarjetas llenas. HNTR usa 9,3 de 16 GB |
| Listas de primeros usos de PengVIn | PengVIn | Sus identificadores no valen en D3D12 |
| Path tracing, FSR ×3 y sombras cercanas finas | Rondas anteriores | Sin novedad que resuelva su causa |

## 10. Decisiones pendientes

1. **¿Se empieza por las fases 0 y 1?** Son las que menos arriesgan y ordenan el resto.
2. **Tráfico y peatones:** Bogdy instala con el 75 %. Aquí se propone el 100 % de fábrica y que lo bajes tú.
3. **Simulación rápida:** necesita 45 minutos de juego tuyos para darla por buena.
4. **`LARP_PTLAS=0` de fábrica** si cuesta menos de un 1 %, aunque no se pueda demostrar que evita el cierre.

## 11. Fuentes

- **Medidas:** pasadas `rbase-1`, `rbase-2`, `base-a1`, `base-b1` y `base-b3` del 29-12-2026. Tablas en [mediciones](hntr-mediciones.md).
- **VIctory Bogdy V3.4.1:** rama `src/engine-v3.4.1` (`b8402e89`), GPL-3.0-o-posterior.
- **PengVIn:** copia del 29-12-2026, GPL-3.0-o-posterior.
- **AMD:** [Ray Regeneration 1.2.1](https://gpuopen.com/manuals/fsr_sdk/techniques/denoising/), [escalador](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-upscaler/), [guía de RDNA](https://gpuopen.com/learn/rdna-performance-guide/), [rayos con RRA](https://gpuopen.com/learn/improving-rt-perf-with-rra/).
- **Microsoft:** [DXR 1.2 y tarjetas](https://devblogs.microsoft.com/directx/?p=12769).
- **Charlas y guías:** [Metro Exodus](https://developer.download.nvidia.com/video/gputechconf/gtc/2019/presentation/s9985-exploring-ray-traced-future-in-metro-exodus.pdf), GTC 2019; [compactación](https://developer.nvidia.com/blog/tips-acceleration-structure-compaction), NVIDIA; [estructuras por partes](https://devblogs.microsoft.com/directx/clas-ptlas-preview/), Microsoft.
- **Otros:** [rayos en RDNA 4](https://old.chipsandcheese.com/?p=35892), de Chips and Cheese; [Assassin's Creed Shadows](https://www.realtimerendering.com/advances/s2025/), SIGGRAPH 2025; [licencia de NRD](https://github.com/NVIDIA-RTX/NRD/blob/master/LICENSE.txt).

## Resultado

30-12-2026. «Probado» es en el juego, con `hntr-escenas`, en el equipo de siempre. Cifras en [mediciones](hntr-mediciones.md#hntr-130).

| Punto | Qué pasó | En la 1.3.0 |
|---|---|---|
| 0.1–0.4 Medir mejor | Hecho. El reparto del procesador por fases no se llegó a medir | Sí |
| 1.1 Estructura superior sin actualizar en sitio | Probado, 3+3: campo y centro suben de 3 a 5 FPS en el 1 % más lento. No se ha demostrado por qué ni que evite cierres | Sí, de fábrica |
| 1.2 y 4.1 Luz indirecta estable | No cuesta FPS (una pasada). El parpadeo no se llegó a mirar | Apagada, solo `LARP_GI_STEADY` |
| 1.3 a 1.8 Los demás interruptores | Probados, una pasada cada uno: sin mejora | Siguen apagados |
| 2.1 Tráfico y peatones | Probado: al 50 %, 1 FPS más conduciendo; al 75 % se confunde con la variación | Ajustes, 100 % de fábrica. Sin probar misiones |
| 2.2 Simulación menos frecuente | Programada y probada, una pasada: sin mejora | No |
| 2.3 Búferes y contadores | Dependían del reparto del procesador, sin medir | No |
| 3.1 Lecturas por la cola de copia | La copia cuesta de 0,08 a 0,13 ms: por debajo del mínimo de 0,2 | No |
| 3.2 Reparto de rayos en paralelo | No está entre los pases que pesan | No |
| 3.3 Shaders a mano y una muestra de luz | Probados: sin mejora. Un tercero quitaba el sol | No |
| 3.4 R1 | Hay de 1.000 a 7.500 objetos, no 100.000 | No |
| 3.4 R2 | No se hizo: obliga a preparar los shaders otra vez | No |
| 3.4 R3 | Programado y probado: solo se salta del 1 al 3 % de las actualizaciones | No |
| 3.4 R4 y R5 | Sin datos que los justifiquen | No |
| 4.2 Espejo de Ray Regeneration | Programado; pasa su prueba en la gráfica. Sin mirar en el juego | Apagado, solo `LARP_RR_MIRROR_RAW` |
| 4.3 Niebla y humo | Probado: quita el rayado y no se nota en los FPS (una pasada) | Ajuste «Niebla limpia», apagado; «PC Calidad» lo enciende |
| 4.4 Reflejos del agua | Programado. En el juego no llegó a encenderse: no encuentra la exposición | No |
| 4.5 Entradas de FSR | Sin hacer | — |
| 5.1 Primer disparo | Programado, sin probar | Apagado, solo `LARP_PREWARM_SHOT` |
| 5.2 Caché del controlador | Programado, sin probar | Apagado, solo `LARP_TRIM_DXC` |
| 5.3 Registro de cierres | Hecho | Sí |
| 5.4 Precarga con pausa | Sin medir | No |
| 6 Lanzador | Vidrio, restablecer todo, copia diaria y aviso del antivirus | Sí |
| 6 bis Prueba de rendimiento | Hecha: siete escenas con multitudes y explosiones | Sí |
| Sin estar en el plan: «PC Calidad» | Preajuste pedido el 30-12-2026 | Sí |

El objetivo de 35 FPS en el 1 % más lento **no se cumple conduciendo** (unos 28); sí en campo, costa y centro.

## Ya hecho

- **README** nuevo, sin historial de versiones. Medidas, problemas y ajustes, en sus propios documentos.
- **Tema de vidrio** en `claude/v13-glass-902882`, sin unir. Compila, pasan las 18 pruebas del lanzador y se ha revisado en un navegador con datos de ejemplo. Sin probar en `HNTR.exe`.
