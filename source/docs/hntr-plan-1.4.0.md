# HNTR 1.4.0: preparar más antes de jugar y mejoras de EngineHook

Escrito el 30-12-2026 sobre `f24c734` (1.3.0) y terminado el 31-12-2026. **Qué ha pasado con cada punto:** en [Resultado](#8-resultado). El resto del documento es el plan tal como se escribió.

**Marcas:** «medido» sale de tu equipo; «de ellos» es una cifra de EngineHook, en el suyo; «estimado» es un cálculo.

- [1. Resumen](#1-resumen)
- [2. Qué se prepara antes de jugar](#2-qué-se-prepara-antes-de-jugar)
- [3. Reglas](#3-reglas)
- [4. Fases](#4-fases)
- [4 bis. Más nativo](#4-bis-más-nativo)
- [5. Fuera del plan](#5-fuera-del-plan)
- [6. Pruebas y orden](#6-pruebas-y-orden)
- [7. Créditos](#7-créditos)
- [8. Resultado](#8-resultado)

## 1. Resumen

1. **Los 190 GB no son shaders.** EngineHook reescribe casi todo el juego en disco: texturas y geometría. HNTR ya hace las texturas (62 GB). Le falta la geometría, las animaciones y las rutas de los personajes: **unos 105 GB más** (estimado).
2. **Preparar más shaders no quita tirones.** En 34 minutos de juego, la espera total por shaders fue de 0,065 segundos (medido). Lo que sí sobra es la espera del menú tras actualizar: 3 min 4 s la primera vez, 7 s la segunda (medido).
3. **La mejor apuesta para conducir es compilar mejor el propio HNTR**, con un perfil grabado mientras juegas (PGO). La base antigua lo tenía y ganó un 2,7 % de media y cerca del 10 % en el 1 % más lento. La 1.3.0 no lo lleva.
4. De EngineHook entran además cuatro mejoras: escritura rápida para Ryzen, recolector de rayos, saltar un pase vacío y retoques de shaders. Y los arreglos de misiones.
5. **Los arreglos de cierres no entran**, por decisión tuya.

Objetivo: el de siempre, 35 FPS reales en el 1 % más lento. Conduciendo está en 28. Ningún punto de aquí ha demostrado que lo consiga.

## 2. Qué se prepara antes de jugar

| Qué | EngineHook | HNTR 1.3.0 | En este plan |
|---|---|---|---|
| Ejecutable del juego | Lo carga y lo parchea en memoria | Lo convierte a programa de PC y sustituye funciones | Nada que añadir |
| Texturas | Sí, a GDeflate; las descomprime la gráfica | **Ya lo hace:** 57 archivos, 62 GB en `packs` | Nada que añadir |
| Shaders | Todos, traducidos | **Ya lo hace** | Solo se rehacen los que se retocan |
| Pipelines (el shader compilado por el controlador) | En un proceso aparte, antes de abrir | Al abrir el juego, con el menú parado | **1.1** |
| Geometría, animaciones y rutas | Sí: es casi todo lo que ocupa de más | No: el procesador las descomprime mientras juegas | **1.2** |
| Estructuras de rayos de la consola | No las lee: en PC no sirven | Por comprobar si las descomprime para nada | **1.3** |
| Lista de pipelines para una instalación nueva | Va con cada versión | Solo una lista corta (2.738) | **1.4** |
| Triángulos para los rayos | Los lee del juego al construir | Los convierte jugando: 974.901 listas en 34 min (medido) | **1.5** |
| El propio programa | Se puede compilar con perfil | Hecho para Zen 3, sin perfil | **4.1** |

### Cuánto ocupa lo que falta

Muestra tomada de tus archivos el 30-12-2026, unos segundos por archivo: las cifras son aproximadas.

| Archivo | Tamaño | Comprimido con zlib | Descomprimido |
|---|---|---|---|
| `levels.rpf` (geometría del mapa) | 76 GB | 71 % | ~115 GB |
| `story000.rpf` | 20 GB | 31 % | ~18 GB |
| `navmeshes.rpf` (rutas) | 6,7 GB | 84 % | ~17 GB |
| `anim.rpf` | 4,4 GB | 90 % | ~15 GB |
| `packs.rpf` | 4,8 GB | 71 % | ~8 GB |
| `core_bvh4.rpf` (rayos de la consola) | 8,3 GB | 91 % | ~129 GB: **no se convierte** |
| `audio.rpf` y `movies.rpf` | 37 GB | No se ha visto | No se convierten |

Con LZ4, que deja el 60 % (de ellos), los ~173 GB útiles quedan en **~105 GB**. En `C:` hay 225 GB libres y en `D:`, 170.

## 3. Reglas

Mandan las de [`AGENTS.md`](../AGENTS.md) y las de medición de la [1.3.0](hntr-plan-1.3.0.md#6-pruebas-con-virage). Además:

1. Una mejora, un interruptor, un commit. Todo nace apagado.
2. Ramas desde `integracion`: `v14-preparar`, `v14-cpu`, `v14-gpu`, `v14-misiones`.
3. Cada dirección del juego se compara byte a byte antes de tocarla. EngineHook usa el mismo ejecutable (BLAKE3 `b99f876b…`).
4. Un preparado nuevo se puede pausar, seguir y borrar. Avisa del espacio **antes** de empezar y nunca deja el disco por debajo de 40 GB libres.
5. Si falta una pieza preparada o está dañada, se lee del juego como ahora. EngineHook se para; HNTR no.
6. No se sube nada del juego: ni piezas, ni shaders, ni listas que los contengan.
7. Solo el orquestador compila y solo se mide con la prueba del lanzador ([reglas](../AGENTS.md#agentes-quién-compila-y-quién-mide)). Donde este plan diga VIrage, `hntr-escenas` o compilación de `diagnostics`, vale esa prueba.

Rutas: `EH/` es `EngineHook-main/enginehook/crates/`.

## 4. Fases

### Fase 0. Tres medidas antes de programar

| Paso | Qué se hace | Qué decide |
|---|---|---|
| 0.1 | Guion que lee, sin tocar el juego, cuánto procesador gasta cada hilo. **Ya escrito como borrador**; falta pasarlo contigo conduciendo | Todo lo de procesador |
| 0.2 | Compilación con `diagnostics`: `dstorage/stats.rs` ya cuenta cuántos MB se descomprimen y cuánto tarda | 1.2 y 1.3 |
| 0.3 | Tiempo de tres sitios: el recolector de rayos (`0x16efab6`), la escritura de listas (`0x25d88c2`) y la conversión de triángulos (`rt.rs`) | 1.5, 2.1 y 2.2 |

Basta una sesión tuya de 10 minutos conduciendo por ciudad.

### Fase 1. Preparar más antes de jugar

#### 1.1 Compilar los pipelines en «Preparar»

- **Hoy:** el juego se abre, compila 83.931 pipelines y el menú espera. Pasa tras cada versión que cambia los shaders.
- **Qué se hace:** HNTR ya trae la orden `larp precompile` (`apps/larp/src/precompile.rs`), con varios procesos y reanudación, pero el lanzador no la usa. Se añade como etapa final de `launcher/…/native_setup/steps.rs`, con su barra, y se repite si cambia el controlador.
- **Terminado cuando:** tras actualizar, el menú espera 10 s o menos, y sin más pipelines compilados al vuelo que ahora.
- **No sube los FPS.**

#### 1.2 Geometría, animaciones y rutas ya descomprimidas

- **Qué hacen ellos:** convierten cada pieza zlib una sola vez. Lo que lee el procesador va en LZ4; lo que lee la gráfica, en GDeflate directo a la memoria de vídeo.
- **Qué se toma:** la parte de LZ4. La directa a la gráfica exige su sistema de memoria, distinto del de HNTR.
- **Cómo ha quedado:**
  - `larp-baker rpf-bake` (`tools/larp-baker/src/rpf_bake.rs`) busca en cada `.rpf` los bloques zlib completos y los guarda en LZ4 en `packs-rpf`, un archivo por GiB. No lee las tablas cifradas del juego, así que no usa ninguna clave. Comprueba cada pieza al hacerla, se puede cortar y seguir, y deja 40 GB libres.
  - `crates/larp-gpu/src/rpf_packs.rs` las sirve por la misma cola de DirectStorage que usaba el zlib. Si falta una pieza o está dañada, se lee del juego.
  - Interruptor: «Geometría preparada», `[graphics] prepared_pieces`. Al cerrar, el registro dice cuántas se usaron (`rpf_packs: hits=`).
  - **Falta:** el botón del lanzador para prepararla, borrarla y elegir disco. Hoy se hace con la orden.
- **Medida:** 514.951 piezas usadas, ninguna fallida, y los FPS iguales. La caída que se vio en Persecución era del fallo de las explosiones, no de la geometría. Queda apagada de fábrica.
- **Plan original** (los pasos 1 y 2 ya no valen):
  1. **Piloto sin gastar 105 GB.** `dstorage/store.rs` ya guarda en disco lo que descomprime de las texturas antiguas. Se amplía a zlib con un tope de 10 GB: das una vuelta, se llena, y la segunda vuelta por el mismo sitio enseña la ganancia real. `LARP_PIECES_STORE=pilot`.
  2. **Conversor completo**, solo si el piloto gana. Lector de los `.rpf` de `EH/enginehook-formats/src/rpf9` y conversión de `EH/enginehook-adapter/src/dstorage/piece_store/convert.rs`. Cada pieza se comprueba al convertirla.
  3. **Lectura en juego** en `execute` de `hosted_dstorage.rs`: si la pieza está, se lee; si no, como ahora.
  4. **Lanzador:** casilla «Preparar también la geometría», con lo que ocupa, elección de disco y botón para borrarla.
- **Se acepta si** el 1 % más lento conduciendo sube 1 FPS o más, o desaparecen los objetos que cargan tarde. **Se descarta si** no se nota: 105 GB sin mejora no compensan.
- **Vigilar:** un mod que cambia un `.rpf` invalida sus piezas. La clave lleva ruta, tamaño y fecha del archivo.

#### 1.3 No descomprimir los rayos de la consola

- **Qué es:** `core_bvh4.rpf` guarda estructuras de rayos en formato de Xbox. HNTR construye las suyas. EngineHook solo guarda los tres datos que el juego consulta.
- **Primero, comprobar** con 0.2 cuántos MB de ese archivo se descomprimen conduciendo. Si son pocos, se deja.
- **Después:** `EH/enginehook-formats/src/packed_bvh.rs` y `EH/…/piece_store/facts.rs`. `LARP_SKIP_CONSOLE_BVH`, con un modo `check` que compara las respuestas con las originales.
- **Lo bueno:** no gasta disco y puede ahorrar RAM. **Riesgo:** medio; un dato mal servido deja objetos sin reflejo o cierra el juego.

#### 1.4 Lista completa para instalaciones nuevas

- A ti no te cambia nada: tu lista ya está hecha. Es para quien descarga el zip.
- Se publica la receta de cada pipeline **sin los shaders**, que se buscan en los archivos del juego de cada uno. `precompile --check-sources` ya sabe decir cuántos aparecen.
- Si alguna receta no se puede separar del contenido del juego, no se publica.

#### 1.5 Triángulos para los rayos

- HNTR convierte listas de triángulos mientras juegas y guarda algunas en memoria. Se pueden guardar en disco junto a 1.2.
- **Solo si** 0.3 dice que pasa de 0,3 ms por cuadro. Va detrás de 1.2 porque usa el mismo almacén.

### Fase 2. Procesador: conducir

#### 2.1 Escritura rápida para Ryzen

- **Qué es:** el juego llena unas listas con una instrucción que en AMD son 42 pasos internos. Se cambia por una normal. En tu 5700X, la escritura suelta va de 1,2 a 8 veces más rápida (medido, con HNTR abierto a la vez).
- **Pasos:** copiar `EH/enginehook-adapter/src/batch_list_fill` como gancho de `apps/larp/src/native/`, con sus tres comprobaciones y sus pruebas. `LARP_BATCH_FILL_PLAIN`.
- **Ganancia esperada:** pequeña. Entra si no empeora nada: escribe exactamente los mismos datos.

#### 2.2 Recolector de rayos

- **Qué es:** la función que recorre los objetos y prepara la lista para los rayos. La suya está reescrita y un segundo hilo va mirando por delante.
- **Tamaño:** grande. Unas 10.200 líneas con pruebas en `enginehook-rt-gather` más el enganche.
- **Condición:** 0.3 tiene que decir que cuesta 1 ms o más por cuadro. No he encontrado en su código cuánto ganan.
- **Pasos:** primero solo comparar, el suyo junto al del juego y con el del juego mandando; después encenderlo sin hilo de ayuda; por último, con él. `LARP_RT_GATHER=check|1|helper`.
- **Cuidado:** `rt_scene.rs` ya usa esa misma llamada. Hay que encadenarlos, no poner uno encima de otro.
- **Se acepta si** el 1 % de la ciudad sube 1 FPS o más y en `check` no hay ninguna diferencia.

### Fase 3. Gráfica

#### 3.1 Saltar el pase de efectos vacío

- Cuando no hay efectos en pantalla, el juego borra una imagen y la reparte por zonas igualmente. `EH/…/wide_clear` lo salta: cuatro llamadas y tres lecturas comprobadas.
- `LARP_SKIP_EMPTY_EFFECTS`. Tamaño pequeño.
- Se prueba con explosiones, humo y lluvia, y sin nada. Fuera si un efecto parpadea o desaparece.

#### 3.2 Retoques de shaders

He cruzado sus retoques con tus tiempos por pase de la 1.3.0. Milisegundos que cuesta **el pase entero**; el ahorro sería solo una parte:

| Retoque | Costa | Campo | Centro | Interior | Ciudad | Decisión |
|---|---|---|---|---|---|---|
| Luz indirecta: no leer dos veces el mismo punto | 0,44 | 0,47 | 0,69 | 0,67 | 0,60 | **1.º** |
| Luces: calcular solo donde hace falta | 0,11 | 0,41 | 0,51 | 0,35 | 0,31 | **2.º** |
| Luz indirecta en el tiempo: lecturas juntas | 0,23 | 0,26 | 0,29 | 0,27 | 0,24 | **3.º** |
| Reflejos en el tiempo | 0 | 0 | 0,26 | 0,08 | 0,02 | Solo si ganan los otros |
| Niebla: lecturas juntas | 0,78 | 0,82 | 0,25 | 0,36 | 0,68 | No: ellos la tienen apagada porque no ganaba |
| Pelo y otros | — | — | — | — | — | No salen entre tus pases medidos |

- **Cómo:** reglas nuevas en `crates/larp-shader/src/emit/by_hash`. Así se vuelven a preparar solo esos shaders, no todos.
- **Primero en un banco**, fuera del juego: misma salida bit a bit y tiempo. Entra lo que ahorre 0,05 ms o más.
- **Techo realista:** unas décimas de milisegundo entre los tres.

### Fase 4. Compilar HNTR con tu forma de jugar

#### 4.1 Perfil (PGO) y enlace completo

- **Qué es:** se compila una versión que apunta qué partes se usan, juegas un rato con ella y se compila otra vez con esos datos. No cambia lo que hace el programa.
- **Hoy:** `scripts/compilar-hntr.ps1` compila para Zen 3 con enlace `thin` y sin perfil. El perfil `dist` (enlace completo) ya está en `Cargo.toml`, sin usar.
- **Pasos:** opciones `-Grabar` y `-Perfil` en el guion; una sesión tuya de 20 minutos con ciudad, campo, lluvia y conducción; compilar; comparar en un recorrido distinto del grabado.
- **Va al final**, para que el perfil incluya todo lo anterior y solo haya que grabar una vez.
- **La sesión de grabar va más lenta.** Es normal.
- El zip público usa el mismo perfil, compilado para cualquier procesador con AVX2.
- **Se acepta si** el 1 % sube 1 FPS o más, o la media un 1 % o más.

### Fase 5. Misiones

De EngineHook, `script_fixes`: corrige los guiones del juego en memoria, al cargarlos. No toca archivos ni partidas.

| Grupo | Cambios | De fábrica |
|---|---|---|
| Elecciones al azar que nunca daban la última opción | 31 | Encendido tras probarlo |
| Diálogos que no sonaban | 18 | Encendido tras probarlo |
| Órdenes que iban a otra persona o coche | 18 | Encendido tras probarlo |
| Trenes parados, compañero que no llega, saltos y recreativa | 5 | Encendido tras probarlo |
| Tiempos de misión iguales a cualquier FPS | 42 | Encendido tras probarlo |
| Los que ellos dejan apagados por dudosos | 51 | **No entran** |

- **Un ajuste** en el lanzador, «Arreglos de misiones», y una variable por grupo para poder aislar un fallo.
- **Choque conocido:** los tiempos de misión y `LARP_SCRIPT_RATE` corrigen lo mismo. Nunca a la vez.
- Un guion que no coincida byte a byte se deja como está y se anota en el registro.
- **Prueba:** una misión principal, un encuentro, un minijuego y un trayecto en tren, con copia de la partida antes. Mis pruebas automáticas no bastan aquí.

### Fase 6. Lanzador y documentos

- «Preparar» enseña cada etapa, cuánto ocupa y cuánto queda libre.
- **Sistema → Espacio:** texturas, geometría y shaders, cada uno con su botón de borrar.
- Ajustes nuevos solo para lo que haya pasado, en los cuatro sitios de siempre.
- Medidas, problemas, README y créditos al día.

## 4 bis. Más nativo

Añadido el 30-12-2026. Lo investigó Neon por encargo tuyo y se ha comprobado contra el código.

**Qué es verdad y qué no:** Windows y el controlador de AMD están siempre en medio, también en EngineHook y en cualquier juego de PC. Y HNTR ya graba cada dibujo **directamente** en una lista de D3D12 de PC, desde el hilo del juego: no guarda las órdenes para repetirlas después (`LARP_DEFER_LISTS`, apagado). Lo que sobra está alrededor:

| Capa que sobra | Qué se hace | Tamaño | En la 1.4.0 |
|---|---|---|---|
| Constantes leídas por el camino lento tras una explosión | Revisar qué escribe el shader del fuego para no perder la zona rápida | S | Sí, prioridad 1 |
| Listas ya grabadas que el juego retiene antes de enviarlas | `LARP_EARLY_SUBMIT`, de EngineHook | S | Se programa |
| Esperas y bloqueos al enviar | Interruptores que ya existían: `LARP_SENDPREP`, `LARP_HOST_OFFLOCK_PREP`, `LARP_PRECISE_COPY_WAIT`, `LARP_INLINE_GFX_PIECES` | S | Se mide |
| Búsquedas y copias por dibujo | `LARP_REBAR_UPLOADED`, `LARP_W4_MEMO_V2`, `LARP_TABLE_REUSE_V3`, `LARP_COPY_MEMO`, `LARP_WHOLE_ATOMIC`, `LARP_SHADOW_FAST_LOOKUP` | S | Se mide |
| Barreras más anchas de lo necesario | `LARP_STORE_PROVENANCE`, `LARP_DEEP_BARRIERS`, `LARP_COPY_BATCH_BARRIERS`, `LARP_BARRIERS_SORTED_RT` | S | Se mide |
| Vigilar la memoria compartida de la consola para saber qué ha cambiado | Enganchar cada sitio del juego que escribe búferes | L | No: riesgo alto |
| Toda la memoria unificada | Es cambiar de base a EngineHook | Meses | No |

## 5. Fuera del plan

| Qué | Por qué |
|---|---|
| **Arreglos de cierres** y ampliar los límites internos del juego | Decisión del usuario, 30-12-2026 |
| Descomprimir el audio | Son 28 GB sin zlib a la vista y falta saber si cuesta. Si 0.1 señala los hilos de sonido, se reabre |
| Convertir los vídeos | Decodificarlos costó 1,3 s de procesador en 34 min (medido) |
| Guardar en disco las estructuras de rayos ya construidas | Dependen del controlador, y las que más cuestan son las de objetos que se mueven |
| Compilar más shaders «por si acaso» | La espera jugando ya es casi cero |
| Librería AGS de AMD | Obliga a preparar todos los shaders otra vez y no hay ninguna cifra que diga cuánto gana |
| Agua fuera de la cola asíncrona, oclusión, búferes de sonido, Anti-Lag 2 y escritura de caché | HNTR ya lo tiene |
| Cambiar de base a EngineHook | Sin generación de cuadros y con el HDR sin terminar |

## 6. Pruebas y orden

| Orden | Qué | Tamaño | Lo que haces tú |
|---|---|---|---|
| 1 | Fase 0 | S | Conducir 10 minutos |
| 2 | 1.1 pipelines en «Preparar» | M | Nada |
| 3 | 2.1 escritura rápida y 3.1 pase vacío | S | Mirar explosiones y humo |
| 4 | 1.2, solo el piloto, y 1.3 si 0.2 lo justifica | M | Dos vueltas por el mismo sitio |
| 5 | Fase 5, misiones | M | Jugar las cuatro pruebas |
| 6 | 3.2 retoques de shaders | M | Nada: primero van al banco |
| 7 | 1.2 completo, si el piloto gana; 1.5 | L | Elegir disco |
| 8 | 2.2 recolector, si 0.3 lo justifica | L | Conducir con `check` |
| 9 | 4.1 perfil | M | Jugar 20 minutos |
| 10 | 1.4 y fase 6 | M | Dar el visto bueno |

- Criterio: criba de una pasada de `hntr-escenas`; para decidir, tres de base y tres con el cambio, alternadas. Al final, `hntr-completo`.
- Antes de instalar se guarda copia de la 1.3.0, los ajustes y las partidas.
- No se publica nada sin que lo pidas.

## 7. Créditos

EngineHook es GPL-3.0 o posterior y desciende de VIctory, larp y Leila. Cada commit que porte algo añade en [`CREDITS.md`](../CREDITS.md) el proyecto, el autor y el archivo, según su `NOTICE` y `docs/provenance.tsv`. Lo que ellos tomaron de otros (la idea de los trabajos de rayos es de PengVIn) se cita también.

## 8. Resultado

31-12-2026. Medido solo con la prueba del lanzador. Cifras en [mediciones](hntr-mediciones.md#hntr-140).

| Punto | Qué pasó | En la 1.4.0 |
|---|---|---|
| 0.1 a 0.3 Medidas previas | Frena la gráfica en las siete escenas (98–100 %). El recorrido de rayos cuesta unos 6 ms de procesador por cuadro; las listas de lotes, 0,03 ms; `core_bvh4.rpf`, unos 12 MB por segundo | Los contadores, en el registro |
| **Fuera del plan: explosiones** | Un shader del fuego hacía perder la memoria rápida de constantes hasta cerrar el juego. Con el arreglo, el 1 % más lento de Persecución sube de 22 a 26 cuando sale el efecto | **Sí, de fábrica** |
| 1.1 Pipelines en «Preparar» | Programado. Tarda 17 minutos y el juego rehace unos 34.000 de 83.968: no se sabe por qué | Apagado, solo `LARP_PREPARE_PIPELINES` |
| 1.2 Geometría preparada | Funciona y no sube los FPS. No se ha medido si los objetos aparecen antes. Se prepara y se borra en Sistema → Espacio | Apagada; ocupa 127 GB |
| 1.3 Rayos de la consola | No se hace: descomprimirlos cuesta poco y el riesgo es alto | No |
| 1.4 Lista para instalaciones nuevas | Programadas las órdenes para crearla sin nada del juego. No se ha creado ninguna | Sin usar |
| 1.5 Triángulos para los rayos | No se hace: los convierte la gráfica, no el procesador | No |
| 2.1 Escritura rápida para Ryzen | Programado y probado: no se nota | Apagado, solo `LARP_BATCH_FILL_PLAIN` |
| 2.2 Recolector de rayos | Programado y comprobado: 26.850 recorridos sin una diferencia. No sube los FPS, porque frena la gráfica | Apagado, solo `LARP_RT_GATHER` |
| 3.1 Pase de efectos vacío | Solo se salta la lectura; el borrado no se puede demostrar que sobre. No se nota | Apagado, solo `LARP_SKIP_EMPTY_EFFECTS` |
| 3.2 Retoques de shaders | Los tres programados y probados juntos: no se nota | Apagados, solo por variable |
| Más nativo: envío temprano | Programado y probado: resta entre 1 y 2 FPS | Apagado, solo `LARP_EARLY_SUBMIT` |
| Más nativo: 14 interruptores que ya existían | Probados en tres grupos: no se nota | Siguen apagados |
| 4.1 Perfil y enlace completo | Hecho: grabado con la prueba del lanzador y medido en dos pasadas. Ni sube los FPS ni ahorra procesador (3,9 ms por cuadro con y sin él) | No. Quedan las opciones `-Grabar` y `-Perfil` del guion |
| 5 Misiones | 111 cambios programados; 3 se quitaron porque podían dejar una misión esperando. **Sin probar jugando:** la prueba de rendimiento no los usa | Ajuste «Arreglos de misiones», apagado |
| Fallo encontrado por el camino | `async_order_ring.rs`: según el compilador, el juego se cerraba al entrar. Registros fijados a mano | Sí |
| 6 Lanzador | Sistema → Espacio, preparar y borrar la geometría, ajuste de misiones | Sí. Sin revisar a mano |

- **No se han ejecutado las pruebas automáticas nuevas:** la regla de esta versión era no hacer compilaciones de prueba. Solo se sabe que compilan.
- El objetivo de 35 FPS en el 1 % más lento **no se cumple** con «PC Calidad»: se llega en costa y espejos; conduciendo son unos 26. Como frena la gráfica, lo que queda por ganar está en los ajustes gráficos o en abaratar pases, no en el procesador.
