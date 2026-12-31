# Mediciones de HNTR

Todas las medidas publicadas, con el equipo, los ajustes y el método. Las reglas para medir están en [AGENTS.md](../AGENTS.md#medir-rendimiento).

## Equipo y ajustes probados

El equipo y los ajustes son los mismos en las medidas de la 1.1.0 y de la 1.2.0.

| | |
|---|---|
| Versión | HNTR 1.2.0 (29-12-2026) y 1.1.0 (`6de3099`, 28-12-2026) |
| Gráfica | AMD Radeon RX 9060 XT 16 GB, controlador 32.0.32031.5009 (Adrenalin 26.12.1) |
| Procesador | AMD Ryzen 7 5700X (8 núcleos, 16 hilos) |
| Memoria | 64 GiB |
| Sistema | Windows 11 Pro 25H2, compilación 26200.10251; plan de energía «Ultimate Performance» |
| Juego | Compilación 1.0.2.1, perfil `series-x` |
| Pantalla | 2560×1440, HDR, pantalla completa, sin VSync ni límite de FPS en HNTR |
| Escalado y generación (base) | FSR Calidad (1712×960), generación de cuadros FSR ×2 |
| Opciones (base) | Anti-Lag 2 y Ray Regeneration apagados, sin desenfoque de movimiento ni viñeta, contador simple |
| Trazado de rayos del juego | Reflejos `Low`, iluminación global `Medium`, sombras de rayos `Low`, BVH `High` |
| Otros ajustes del juego | Iluminación `Medium`; sombras, texturas y pelo `High`; agua y volumétricos `Custom` |

## Rendimiento

### HNTR 1.5.0

Medido el 31-12-2026 solo con «Empezar prueba» del lanzador, en el mismo equipo y con los ajustes de la 1.4.0: «PC Calidad», 2560×1440 con HDR, FSR Calidad y generación ×2. FPS reales, media / 1 % más lento. Cada fila es la media de dos pasadas. El escritorio estaba a 1080p: los dos motores dibujan a 2560×1440 y Windows lo reduce.

#### DirectX 12

| Configuración | Costa | Campo | Multitud, mediodía | Multitud, lluvia | Espejos | Interior | Persecución |
|---|---|---|---|---|---|---|---|
| 1.4.0, para comparar | 40,2 / 35,7 | 38,2 / 34,8 | 37,0 / 32,6 | 39,0 / 28,7 | 37,0 / 35,1 | 40,6 / 31,5 | 35,0 / 26,8 |
| **1.5.0, como viene de fábrica** | 40,5 / 35,8 | 38,5 / 34,7 | 36,9 / 31,9 | 39,1 / 28,1 | 37,2 / 34,8 | 40,9 / 31,6 | 34,8 / 25,7 |
| Con «Esperas e hilos rápidos» | 40,4 / 35,8 | 38,6 / 34,8 | 37,3 / 32,4 | 39,2 / 28,2 | 37,1 / 35,2 | 40,8 / 31,4 | 34,8 / 25,8 |

- **La 1.5.0 rinde como la 1.4.0.** Lo que más cambia es el 1 % más lento de Persecución: 26,2 y 25,2 frente a 26,2 y 27,4. Con dos pasadas no se demuestran diferencias de 1 o 2 FPS.
- **«Esperas e hilos rápidos» no sube los FPS.** Sigue frenando la gráfica, del 98 al 100 %. Se queda apagado.
- **«Lectura adelantada» no está medida.** La prueba la desactiva.
- **Un cierre de la gráfica** (`0x887A0006`) en nueve arranques, a los 40 segundos de abrir el juego, igual que en la 1.4.0 (dos en unos 28). No ocurrió en ninguna pasada de esta tabla.

#### Los dos motores

Vulkan se midió con su configuración igualada a «PC Calidad»: 54 ajustes con el mismo valor y otros dos con el más cercano. Cinco no existen en ese motor.

| Motor | Costa | Campo | Multitud, mediodía | Multitud, lluvia | Espejos | Interior | Persecución |
|---|---|---|---|---|---|---|---|
| **DirectX 12** | 40,5 / 35,8 | 38,5 / 34,7 | 36,9 / 31,9 | 39,1 / 28,1 | 37,2 / 34,8 | 40,9 / 31,6 | 34,8 / 25,7 |
| **Vulkan** | 35,9 / 28,7 | 29,3 / 24,6 | 37,0 / 26,6 | 42,0 / 27,9 | 45,7 / 37,7 | 36,5 / 18,8 | 34,7 / 19,5 |

- **DirectX 12 va mejor en conjunto.** Su 1 % más lento es más alto en seis de las siete escenas, por muy poco bajo la lluvia. En Persecución: 25,7 frente a 19,5.
- **Vulkan gana en los espejos** (45,7 frente a 37,2) y tiene más media en la multitud con lluvia. Pierde en costa, campo e interior.
- **Memoria de vídeo:** unos 14,0 GB con Vulkan y 10,6 GB con DirectX 12, en una gráfica de 16 GB.
- **Un cuelgue de la gráfica con Vulkan** en diez arranques, al pasar de la tormenta al interior. No ocurrió en las dos pasadas de la tabla.
- **Qué es igual y qué no.** Son iguales la cámara, la hora, la gente y el tráfico pedidos y las explosiones. No lo son la partida de la que parten, la resolución interna (1696×960 en Vulkan, 1712×960 en DirectX 12), la versión de FSR ni cómo pone cada uno el clima: Vulkan mantiene el tipo de clima y DirectX 12 busca uno parecido en el calendario del juego. Las diferencias de 1 o 2 FPS no dicen nada.
- Los dos motores tienen la gráfica del 97 al 100 % en todas las escenas.

### HNTR 1.4.0

Medido el 30 y el 31-12-2026 solo con la prueba del lanzador (`hntr-completo`), con tus ajustes: «PC Calidad», 2560×1440 con HDR, FSR Calidad y generación ×2. FPS reales, media / 1 % más lento.

**En las siete escenas frena la gráfica** (del 98 al 100 % de uso). Por eso las mejoras de procesador no suben los FPS.

#### Las explosiones

El efecto del fuego hacía que HNTR dejara de usar la memoria rápida de constantes hasta cerrar el juego. No sale en todas las pasadas: aquí solo cuentan aquellas en las que salió.

| Persecución, pasadas con el efecto | Pasadas | 1 % más lento | FPS tras el efecto |
|---|---|---|---|
| Sin el arreglo | 4 | 21,9 (19,9–23,8) | de 24 a 31 |
| Con el arreglo (`LARP_AUDITED_FIRE`) | 4 | 26,4 (26,0–26,9) | 35 y 36 |

Las cuatro pasadas con el arreglo llevaban además otros interruptores que no cambian nada (tabla siguiente). Hubo una quinta con el envío temprano, que resta FPS por su cuenta: 23,5, sin caída tras el efecto.

**Es seguro hasta donde se ha comprobado:** en una pasada se calculó dónde escribía cada uno de los 31 usos del shader, y ninguno tocó esa memoria.

#### Todo lo demás

| Configuración | Pasadas | Costa | Campo | Multitud, mediodía | Multitud, lluvia | Espejos | Interior | Persecución |
|---|---|---|---|---|---|---|---|---|
| **Base** | 2 | 40,1 / 35,8 | 38,2 / 34,6 | 37,1 / 32,4 | 39,1 / 27,8 | 37,0 / 35,2 | 40,6 / 31,7 | 34,8 / 26,3 |
| **La 1.4.0 instalada** | 2 | 40,2 / 35,7 | 38,2 / 34,8 | 37,0 / 32,6 | 39,0 / 28,7 | 37,0 / 35,1 | 40,6 / 31,5 | 35,0 / 26,8 |
| Geometría preparada | 1 | 40,2 / 35,9 | 38,2 / 34,8 | 36,8 / 32,1 | 38,9 / 27,8 | 36,9 / 34,8 | 40,8 / 31,6 | 34,6 / 26,2 |
| Tres retoques de shaders | 1 | 40,3 / 35,8 | 38,3 / 35,0 | 37,0 / 32,7 | 39,1 / 27,6 | 37,2 / 34,9 | 40,7 / 31,5 | 34,6 / 25,8 |
| Recolector de rayos (`LARP_RT_GATHER=1`) | 1 | 40,0 / 35,7 | 38,3 / 34,8 | 36,9 / 31,6 | 39,3 / 26,9 | 36,7 / 33,5 | 40,3 / 31,2 | 34,7 / 27,1 |
| Recolector, efectos vacíos y listas de lotes | 1 | 40,3 / 35,9 | 38,2 / 34,8 | 36,7 / 31,5 | 39,0 / 27,2 | 36,9 / 35,1 | 40,5 / 31,1 | 34,5 / 26,1 |
| Envío temprano, efectos vacíos y listas de lotes | 1 | 38,8 / 34,2 | 37,1 / 33,7 | 35,6 / 30,7 | 37,1 / 26,4 | 35,6 / 34,1 | 38,9 / 30,5 | 33,6 / 23,5 |
| Interruptores de envío | 1 | 40,1 / 35,6 | 38,2 / 34,6 | 36,6 / 32,0 | 39,0 / 28,5 | 37,1 / 35,4 | 40,5 / 31,4 | 34,3 / 26,0 |
| Interruptores de copias por dibujo | 1 | 40,2 / 36,0 | 38,3 / 34,9 | 37,2 / 32,9 | 38,9 / 28,2 | 36,9 / 34,9 | 40,7 / 31,4 | 34,6 / 26,7 |
| Interruptores de barreras | 1 | 40,1 / 35,7 | 38,2 / 34,6 | 37,0 / 31,9 | 38,9 / 28,4 | 37,2 / 35,3 | 40,3 / 31,5 | 34,9 / 26,9 |

- Desde «Tres retoques», todas menos «Recolector de rayos» llevan el arreglo de las explosiones. «La 1.4.0 instalada» lo trae de fábrica: el efecto salió en una de sus dos pasadas y no hubo caída.
- **El envío temprano empeora las siete escenas:** añade 60 envíos por cuadro.
- **El recolector de rayos da lo mismo que el del juego:** 26.850 recorridos y 58,8 millones de objetos comparados, sin una sola diferencia. El original cuesta unos 6 ms de procesador por cuadro.
- **Con una pasada** no se demuestran diferencias de 1 FPS. Ninguna de estas filas se acerca a lo que pide el plan.
- **Dos cierres de la gráfica** (`0x887A0006`) en unos 28 arranques, los dos a los 40 segundos de abrir el juego y antes de cualquier explosión, como el de la 1.3.0.

#### Compilar con perfil de uso

| Persecución | Pasadas | Media / 1 % más lento | Procesador por cuadro |
|---|---|---|---|
| Sin perfil | 2 | 34,8 / 26,4 y 34,9 / 26,1 | 3,95 y 3,87 ms |
| Con perfil y enlace completo (Rust 1.100) | 2 | 34,8 / 27,0 y 34,7 / 26,1 | 3,83 y 3,91 ms |

Las otras seis escenas, iguales. No se usa.

### HNTR 1.3.0

Medido el 30-12-2026 con VIrage 1.0.0 y el recorrido `hntr-escenas` ([qué tiene](hntr-plan-1.3.0.md#el-recorrido-principal-hntr-escenas)), con el motor previo al publicado: lo que se quitó después estaba apagado.

**No se puede comparar con las tablas de la 1.2.0:** cambian el recorrido y los ajustes. Aquí la base es el preajuste PS5 Pro con FSR Calidad, texturas de pantalla, árboles ×2, sol con rayos `Medium` y más opciones en `High`; a 2560×1440 con HDR y generación ×2.

FPS reales, media / 1 % más lento. Entre paréntesis, mínimo y máximo del 1 % más lento.

| Configuración | Pasadas | Costa | Campo | Centro | Interior | Ciudad, conduciendo |
|---|---|---|---|---|---|---|
| **1.3.0** | 6 | 49,1 / 42,8 (42,2–43,4) | 41,9 / 37,6 (37,3–37,7) | 42,9 / 37,3 (36,6–37,9) | 43,4 / 32,6 (30,9–34,1) | 37,6 / 28,3 (26,7–29,1) |
| Con la estructura de rayos de la 1.2.0 (`LARP_PTLAS=1`) | 3 | 48,9 / 42,8 (42,6–42,9) | 41,1 / 34,9 (34,7–35,0) | 42,0 / 32,4 (31,8–32,9) | 43,0 / 32,6 (31,9–33,0) | 37,6 / 28,4 (28,3–28,5) |
| Tráfico y peatones al 75 % | 4 | 49,3 / 43,1 (42,7–43,5) | 42,1 / 37,8 (37,8–37,9) | 43,2 / 37,6 (36,6–38,3) | 43,6 / 33,4 (32,2–34,5) | 38,1 / 28,9 (28,5–29,4) |
| Tráfico y peatones al 50 % | 3 | 49,5 / 43,0 (42,5–43,3) | 42,3 / 37,9 (37,7–38,2) | 44,1 / 38,1 (37,8–38,4) | 43,7 / 33,3 (31,3–34,8) | 38,7 / 29,4 (29,2–29,7) |
| Preajuste «PC Calidad» | 1 | 45,9 / 40,1 | 40,4 / 36,7 | 39,9 / 34,7 | 43,3 / 33,3 | 37,2 / 28,8 |
| Niebla limpia | 1 | 49,1 / 42,9 | 41,9 / 37,4 | 42,8 / 36,9 | 43,4 / 32,4 | 37,6 / 28,3 |

- **La mejora está en los peores momentos del campo y del centro:** de 34,9 a 37,6 y de 32,4 a 37,3. En la ciudad no cambia nada.
- **Una sola pasada** no demuestra diferencias de 1 o 2 FPS: las filas de «PC Calidad» y de la niebla son orientativas.
- Tres de las pasadas de la base y del tráfico llevan nota: entre un 5,1 y un 6,8 % de procesador ajeno, cuando el límite de VIrage es 5.

Prueba propia `hntr-completo`, con multitudes, tormenta, persecución y 14 explosiones. La segunda de «PC Calidad» se lanzó desde el botón del lanzador, ya con la 1.3.0 definitiva:

| Configuración | Todo | Multitud a mediodía | Multitud de noche con lluvia | Persecución |
|---|---|---|---|---|
| Base | 37,5 / 26,1 | 38,7 / 32,8 | 40,7 / 27,1 | 35,0 / 25,5 |
| «PC Calidad», primera | 36,7 / 27,0 | 37,1 / 31,3 | 39,4 / 27,7 | 34,5 / 26,3 |
| «PC Calidad», segunda | 36,4 / 23,6 | 37,0 / 32,3 | 39,1 / 28,8 | 34,1 / 22,4 |

**Un cierre de la gráfica.** De las tres veces que esta prueba arrancó con «PC Calidad», una se cerró a los 42 segundos (`0x887A0006`) y dos terminaron. En el resto de pasadas del día no hubo ninguno. La causa no se conoce.

**Sin probar:** los 34 minutos seguidos que sí se pasaron con la 1.2.0 y jugar misiones con menos tráfico.

### HNTR 1.2.0

Medido el 29-12-2026 con VIrage. Los **FPS reales** son los cuadros que dibuja el motor del juego, sin los generados. Media de las pasadas y, entre paréntesis, mínimo y máximo.

- **Con todo lo nuevo apagado rinde igual que la 1.1.0:** 43,2 FPS reales.
- **Todo lo nuevo está apagado de fábrica.** Cada fila enciende una sola cosa.
- **«Ultra» cuesta un 7 % de media y un 17 % en el 1 % más lento.** «Equilibrado» y «Calidad», menos de un 1 % de media.
- **34 minutos seguidos sin cierres**, con la memoria de vídeo estable entre 9,4 y 9,9 GB.

Recorrido corto (ciudad, costa y casa):

| Configuración | Pasadas | FPS reales | Frente a la base | 1 % más lento | Memoria de vídeo, pico (MiB) |
|---|---|---|---|---|---|
| Base (Calidad, ×2) | 6 | 43,2 (43,1–43,2) | — | 34,0 (33,6–34,2) | 9332 |
| Texturas para la resolución de la pantalla | 2 | 43,0 (42,9–43,1) | −0,4 % | 34,1 (34,1–34,2) | 9422 |
| Distancia de árboles ×1,5 | 2 | 43,2 (43,1–43,2) | 0 % | 33,9 (33,9–34,0) | 9420 |
| Distancia de árboles ×2 | 2 | 43,1 (43,0–43,1) | −0,3 % | 33,8 (33,6–33,9) | 9317 |
| Rayos: Equilibrado | 2 | 42,9 (42,9–43,0) | −0,5 % | 33,1 (33,0–33,2) | 9379 |
| Rayos: Calidad | 2 | 42,9 (42,8–43,0) | −0,6 % | 33,5 (33,4–33,6) | 9326 |
| Rayos: Ultra | 2 | 40,2 (40,2–40,3) | −6,8 % | 28,3 (28,0–28,6) | 9982 |
| Sombras del sol `Ultra` (ya existía) | 2 | 41,7 (41,7–41,7) | −3,4 % | 33,4 (33,3–33,4) | 9558 |
| Diagnóstico de cierres | 2 | 39,8 (39,8–39,8) | −7,8 % | 31,3 (31,2–31,3) | 9349 |

«Rayos: Ultra» se midió con sus ajustes sueltos, los mismos que pone el escalón publicado.

Conducción rápida (150 y 220 km/h):

| Configuración | Pasadas | FPS reales | 1 % más lento |
|---|---|---|---|
| Base | 2 | 38,5 (38,3–38,6) | 27,5 (27,2–27,7) |
| Texturas para la resolución de la pantalla | 2 | 38,6 (38,6–38,7) | 28,2 (28,0–28,4) |
| Distancia de árboles ×2 | 2 | 38,6 (38,5–38,7) | 28,0 (27,9–28,1) |

Imagen: entre 36 y 37 vistas por opción, a 2560×1440. «Equilibrado» y «Calidad» no se distinguen con claridad de la base. Con la distancia de árboles no falta ningún árbol, sombra ni reflejo.

### Pruebas sueltas previas (1.1.0)

Hechas el 28-12-2026 para decidir qué entraba. **Una pasada por fila**, con variables o ajustes sueltos, no con las opciones de la 1.2.0. Recorrido corto; base de esta serie: 43,2 FPS reales y 34,1 en el 1 % más lento.

| Prueba | FPS reales | Frente a la base | 1 % más lento | Memoria de vídeo, pico (MB) |
|---|---|---|---|---|
| Base | 43,2 | — | 34,1 | 9245 |
| Texturas para la resolución de la pantalla (`LARP_STREAM_OUTPUT_MIPS`) | 43,1 | −0,3 % | 33,9 | 9599 |
| Sombras del sol `Ultra` | 41,6 | −3,7 % | 33,0 | 9770 |
| Sombras del sol con rayos `Medium` | 40,9 | −5,3 % | 32,2 | 9531 |
| Iluminación global alta, reflejos medios y acabado nítido | 43,1 | −0,4 % | 33,7 | 9481 |
| Todos los ajustes de rayos al máximo, sol con rayos `Medium` | 36,8 | −14,9 % | 27,1 | 10704 |

En conducción rápida, «Distancia de dibujado» ×1,25 costó un 3,1 % y ×1,5 un 5,9 % (una pasada cada una).

### HNTR 1.1.0

Medido el 28-12-2026 con HNTR 1.1.0. Los **FPS reales** son los cuadros que dibuja el motor del juego. Los **FPS mostrados** incluyen los generados. El objetivo del proyecto son **35 FPS reales estables**.

En cada casilla está la media de las pasadas y, entre paréntesis, el mínimo y el máximo.

#### Qué dicen las cifras (1.1.0)

- **La media supera los 35 FPS reales. El 1 % más lento no llega** en la ciudad (33,0) ni en los recorridos rápidos (28,8 a 150 km/h y 27,6 a 220 km/h).
- **Ray Regeneration cuesta un 17 %** de FPS reales. La cifra incluye trazar los reflejos opacos a resolución completa, que se activa con ella.
- **La generación ×2 baja los FPS reales:** 48,5 sin ella y 43,6 con ella. La medida sin generación es de una sola pasada.
- **Anti-Lag 2 cuesta un 1 %** de FPS reales. Su 1 % más lento sale algo mejor (35,0 frente a 34,2), una diferencia pequeña. **Su latencia no se ha medido.**
- **FSR Equilibrado da un 7 % más y Rendimiento un 13 % más** que Calidad. La calidad de imagen no se ha comparado.

#### Resumen por opción (recorrido corto) (1.1.0)

Ciudad, costa y casa juntas.

| Configuración | Pasadas | FPS reales | Frente a la base | 1 % más lento | p99 (ms) | FPS mostrados | Memoria de vídeo, pico (MiB) |
|---|---|---|---|---|---|---|---|
| Base (Calidad, ×2) | 3 | 43,6 (43,6–43,7) | — | 34,2 (33,9–34,4) | 28,0 (27,9–28,2) | 87,3 (87,2–87,3) | 9390 |
| Anti-Lag 2 | 2 | 43,2 (43,2–43,2) | −1,0 % | 35,0 (34,9–35,1) | 27,6 (27,5–27,7) | 86,4 (86,3–86,5) | 9358 |
| Ray Regeneration | 2 | 36,1 (36,1–36,2) | −17,2 % | 27,6 (27,5–27,7) | 34,6 (34,4–34,8) | 72,2 (72,1–72,4) | 9715 |
| FSR Equilibrado | 2 | 46,7 (46,6–46,9) | +7,1 % | 37,0 (36,3–37,6) | 25,9 (25,5–26,3) | 93,5 (93,3–93,7) | 9143 |
| FSR Rendimiento | 2 | 49,3 (49,2–49,3) | +12,9 % | 39,8 (39,3–40,3) | 24,2 (24,0–24,4) | 98,5 (98,5–98,6) | 8898 |
| Sin generación de cuadros | 1 | 48,5 | +11,2 % | 37,8 | 25,0 | 48,5 | 9117 |

#### Recorrido oficial por zona (base, 2 pasadas) (1.1.0)

Recorrido `virage-reference` de VIrage.

| Zona | FPS reales | 1 % más lento | p99 (ms) | Peor cuadro (ms) | FPS mostrados | Memoria de vídeo, pico (MiB) |
|---|---|---|---|---|---|---|
| Carretera de los cayos | 51,5 (51,3–51,6) | 44,6 (44,3–44,9) | 21,9 (21,8–21,9) | 25,1 | 103,0 (102,7–103,3) | 8250 |
| Ciudad | 41,8 (41,6–42,1) | 33,0 (32,9–33,1) | 29,1 (28,7–29,5) | 33,8 | 83,6 (83,1–84,1) | 9358 |
| Costa | 45,4 (45,4–45,5) | 38,2 (37,9–38,4) | 25,1 (25,1–25,1) | 32,8 | 90,9 (90,7–91,0) | 9508 |
| Carretera del puerto | 43,8 (43,8–43,9) | 38,7 (38,6–38,7) | 25,4 (25,3–25,4) | 29,2 | 87,6 (87,5–87,8) | 8784 |
| Interior de una casa | 44,0 (43,9–44,0) | 35,3 (34,9–35,7) | 27,5 (27,4–27,5) | 32,8 | 87,9 (87,9–88,0) | 9321 |
| Rápido, 150 km/h | 39,0 (39,0–39,1) | 28,8 (28,6–29,0) | 33,3 (32,9–33,7) | 45,7 | 78,1 (77,9–78,2) | 9936 |
| Rápido, 220 km/h | 38,7 (38,7–38,7) | 27,6 (27,2–27,9) | 34,1 (33,8–34,3) | 59,0 | 77,4 (77,4–77,4) | 9786 |
| **Total** | 41,8 (41,8–41,8) | 29,2 (29,0–29,5) | 32,5 (32,3–32,8) | 59,0 | 83,6 (83,5–83,7) | 9936 |

#### Comparación por zona (recorrido corto) (1.1.0)

FPS reales:

| Configuración | Pasadas | Ciudad | Costa | Casa |
|---|---|---|---|---|
| Base (Calidad) | 3 | 41,7 (41,6–41,7) | 45,4 (45,2–45,5) | 43,9 (43,8–44,0) |
| Anti-Lag 2 | 2 | 41,2 (41,0–41,3) | 45,0 (45,0–45,1) | 43,5 (43,4–43,6) |
| Ray Regeneration | 2 | 34,1 (34,1–34,1) | 38,0 (37,9–38,1) | 36,3 (36,3–36,4) |
| FSR Equilibrado | 2 | 44,4 (44,3–44,5) | 48,5 (48,5–48,5) | 47,5 (47,3–47,8) |
| FSR Rendimiento | 2 | 46,0 (46,0–46,1) | 51,4 (51,4–51,4) | 50,6 (50,6–50,7) |
| Sin generación | 1 | 45,8 | 50,9 | 49,0 |

1 % más lento, en FPS reales:

| Configuración | Pasadas | Ciudad | Costa | Casa |
|---|---|---|---|---|
| Base (Calidad) | 3 | 33,0 (32,6–33,5) | 38,4 (38,4–38,6) | 35,2 (34,3–35,7) |
| Anti-Lag 2 | 2 | 34,1 (34,0–34,3) | 38,7 (38,4–39,0) | 35,3 (35,3–35,4) |
| Ray Regeneration | 2 | 26,5 (26,5–26,5) | 32,8 (32,6–33,0) | 29,4 (29,3–29,5) |
| FSR Equilibrado | 2 | 35,8 (35,0–36,5) | 41,1 (41,0–41,3) | 38,0 (37,9–38,1) |
| FSR Rendimiento | 2 | 38,6 (37,9–39,3) | 43,7 (43,6–43,8) | 40,7 (40,3–41,1) |
| Sin generación | 1 | 36,5 | 42,0 | 37,6 |

FPS mostrados:

| Configuración | Pasadas | Ciudad | Costa | Casa |
|---|---|---|---|---|
| Base (Calidad) | 3 | 83,3 (83,2–83,5) | 90,8 (90,5–91,0) | 87,9 (87,7–88,1) |
| Anti-Lag 2 | 2 | 82,3 (82,0–82,6) | 90,1 (89,9–90,2) | 87,0 (86,9–87,1) |
| Ray Regeneration | 2 | 68,2 (68,1–68,2) | 76,0 (75,7–76,2) | 72,7 (72,5–72,9) |
| FSR Equilibrado | 2 | 88,8 (88,6–89,0) | 97,0 (96,9–97,0) | 95,1 (94,6–95,5) |
| FSR Rendimiento | 2 | 92,1 (92,0–92,1) | 102,8 (102,8–102,9) | 101,3 (101,3–101,4) |
| Sin generación | 1 | 45,8 | 50,9 | 49,0 |

Otras opciones (`LARP_FG_REAL_AHEAD`, `LARP_LIGHTING_OWN_VIEW` y `LARP_WATER_GLASS`) solo tienen una pasada cada una, del 27-12-2026, sin diferencias que se puedan dar por ciertas.

#### Cómo se midió (1.1.0)

- [VIrage 1.0.0](https://github.com/VIrage-bench/VIrage/releases/tag/v1.0.0) con el guion [medir-virage.ps1](../scripts/medir-virage.ps1): cada pasada es un proceso y una partida nuevos, con cámara automática, clima soleado y de 12:00 a 22:00.
- Con otros programas abiertos en segundo plano; carga ajena media por debajo del 5 % de CPU. Sin teclado ni ratón y con el juego siempre en primer plano.
- Se descartaron dos pasadas del recorrido oficial por carga ajena.
- **1 % más lento:** media, en FPS, del 1 % de cuadros más largos. **p99:** el 99 % de los cuadros tardó ese tiempo o menos.
- **FPS mostrados:** presentaciones que cuenta Windows. No miden lo que llega a la pantalla.
- **Total:** se calcula juntando los cuadros de todas las zonas, no promediando filas.
- La primera zona de cada pasada empieza con las cachés en frío, tras 5 s de calentamiento que no cuentan.
- **No cubre** conducir a mano, andar, menús, mapa, misiones, combate, lluvia, cargar o guardar, sesiones largas, latencia ni calidad de imagen.

## Qué está probado y qué no

Las pruebas de la 1.2.0 en el juego son recorridos automáticos con la cámara volando. **Nadie ha conducido, andado ni jugado una misión con ella todavía.** Las medidas son de la compilación anterior a retirar las sombras cercanas y cambiar «Ultra»; la final pasó las pruebas automáticas y no se ha vuelto a abrir en el juego.

| Probado en el juego | Sin probar |
|---|---|
| Abrir el lanzador nuevo instalado y leer los ajustes guardados (1.2.0) | Preparar, cambiar ajustes y jugar desde el lanzador nuevo |
| Recorridos automáticos de VIrage y 34 minutos seguidos (1.2.0) | Texturas y distancia de árboles a pie o conduciendo |
| FPS e imagen de cada opción nueva (1.2.0) | Que el diagnóstico recoja la causa de un cierre real |
| Uso de la gráfica en el contador: 99–100 %, y 97–98 % según VIrage (1.2.0) | Modo estable y tope de FPS en pausa |
| Encender y apagar Anti-Lag 2 y Ray Regeneration (1.1.0) | Noche, lluvia y combate con las opciones nuevas |
| FPS con FSR Calidad, Equilibrado y Rendimiento | Guardar y cargar desde la 1.1.0, cuyo código de guardado cambió |
| FPS con Anti-Lag 2, Ray Regeneration y sin generación | Conducir a mano, mapa, menús, F10 y Alt+Intro |
| Capturas de un coche con FSR ×2, sin doble contorno (1.1.0) | Cuánto reduce la latencia Anti-Lag 2 |
| | Cualquier gráfica que no sea la RX 9060 XT |

Las protecciones contra cierres no se pueden dar por comprobadas hasta que se produzca la situación que evitan.
