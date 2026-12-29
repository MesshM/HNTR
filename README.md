# HNTR

Motor de compatibilidad y lanzador para ejecutar en **Windows 11 con Radeon** un título de Xbox Series (GDK) del que ya tengas una copia. Usa DirectX 12. Este documento describe la versión 1.2.0.

![Lanzador de HNTR, pantalla de inicio](source/docs/imagenes/lanzador.jpg)

| Gráficos | Iluminación y rayos |
|---|---|
| ![Sección de gráficos](source/docs/imagenes/lanzador-graficos.jpg) | ![Sección de iluminación y rayos](source/docs/imagenes/lanzador-rayos.jpg) |

Capturas de la interfaz en un navegador, con datos de ejemplo.

> **No incluye ningún archivo de juego.** Tienes que aportar tu propia copia legal.

## Índice

- [Novedades de la 1.2](#novedades-de-la-12)
- [Requisitos](#requisitos)
- [Uso](#uso)
- [Equipo y ajustes probados](#equipo-y-ajustes-probados)
- [Rendimiento](#rendimiento)
- [Qué está probado y qué no](#qué-está-probado-y-qué-no)
- [Funciones y estado](#funciones-y-estado)
- [Ajustes y teclas](#ajustes-y-teclas)
- [Dónde se guarda cada cosa](#dónde-se-guarda-cada-cosa)
- [Defectos conocidos](#defectos-conocidos)
- [Problemas frecuentes](#problemas-frecuentes)
- [Preguntas](#preguntas)
- [Compilar](#compilar)
- [Organización del código](#organización-del-código)
- [Créditos y licencia](#créditos-y-licencia)

## Novedades de la 1.2

- **Lanzador nuevo.** Nueve secciones con buscador, preajustes como tarjetas, una explicación en cada opción y tema claro «Cristal» (el oscuro, «Atardecer», sigue). Señala lo que pide reiniciar y lo que no cuenta porque otra opción manda.
- **Imagen** (apagado de fábrica): texturas para la resolución de la pantalla y árboles con detalle hasta más lejos. Casi no cuestan FPS, pero en las capturas a 1440p no se vio diferencia.
- **Trazado de rayos:** un solo ajuste de calidad con cuatro escalones. De fábrica no cambia nada.
- **Contador:** uso de la gráfica; el completo añade reloj, vatios y temperatura.
- **Cierres de la gráfica:** diagnóstico opcional, motivo real de Windows, los cinco últimos registros, modo estable y tope de FPS en pausa y mapa.
- **Generación de cuadros:** queda en FSR ×2. Se retira MVFG.

No entra en la 1.2.0:

| Función | Motivo |
|---|---|
| Path tracing | En interiores salen puntos de colores: falta un filtro de ruido. [Detalle](source/docs/hntr-path-tracing.md) |
| FSR ×3 | La DLL de AMD acepta la petición, pero solo entrega un cuadro. [Detalle](source/docs/hntr-fsr-y-ray-regeneration.md) |
| MVFG (×2 a ×6) | Deja un doble contorno detrás de lo que se mueve. Se retira de las opciones |
| XeSS por encima de ×2 | El tope de ×2 vale para todos los generadores |
| Sombras cercanas más finas | Volvían rosa un cristal, dejaban un salón a oscuras y no mejoraban ninguna sombra visible |
| Fundido más largo entre modelos de árboles | Las capturas no confirmaron la causa del parpadeo |

Un `mvfg` o un multiplicador mayor que ya estuvieran guardados no se borran: funcionan como FSR ×2.

De la 1.1: protecciones contra cierres conocidos, partidas más seguras, dos correcciones de luz, Anti-Lag 2 y FSR Ray Regeneration (estos dos, apagados).

La base, desde la 1.0:

- **Modo nativo:** el juego se convierte una vez y los shaders y las texturas se preparan de antemano para tu gráfica.
- **Solo AMD:** escalado y generación de cuadros con FSR; XeSS y DittoSR como escaladores alternativos.
- **Lanzador en español** con ajustes, partidas, mods y registros.
- **Contador de FPS** con F9 y ajustes dentro del juego con F10.
- **Todo en una carpeta**, sin usar AppData.

## Requisitos

| | |
|---|---|
| Sistema | Windows 11 de 64 bits, en un disco NTFS |
| Gráfica | Radeon con trazado de rayos y mesh shaders. Probado solo en una RX 9060 XT de 16 GB |
| Procesador | x86-64 con AVX2. Se compila a medida para Zen 3 y Zen 4 |
| Espacio | Unos 65 GB libres además del juego; mejor en un SSD NVMe |
| Juego | Tu copia. Las protecciones contra cierres solo actúan con la versión 1.0.2.1 de Series X |

Otras gráficas AMD podrían funcionar; no se han probado.

## Uso

1. Abre `HNTR.exe`.
2. Elige la carpeta de tu juego y pulsa **Preparar**. Se puede pausar y seguir después.
3. Pulsa **Jugar**.

Si cambias HDR, usa **Sistema → Volver a preparar** para rehacer los shaders.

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

- [VIrage 1.0.0](https://github.com/VIrage-bench/VIrage/releases/tag/v1.0.0) con el guion [medir-virage.ps1](source/scripts/medir-virage.ps1): cada pasada es un proceso y una partida nuevos, con cámara automática, clima soleado y de 12:00 a 22:00.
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

## Funciones y estado

| Función | De fábrica | Estado |
|---|---|---|
| Modo nativo (conversión y preparación previa) | Activado | En uso |
| Escalado FSR: Calidad, Equilibrado y Rendimiento | Se elige en el lanzador | Medidos; imagen sin comparar |
| Generación de cuadros FSR ×2 | Se elige en el lanzador | Medida encendida y apagada |
| Texturas para la resolución de la pantalla | Apagado | Medido; sin mejora visible |
| Distancia de árboles | Apagado | Medido; sin mejora visible |
| Calidad del trazado de rayos | Personalizada (no cambia nada) | Medido |
| Uso de la gráfica en el contador | Con el contador | Probado |
| Tope de FPS en pausa y mapa | Apagado | Sin probar |
| Diagnóstico de cierres de la gráfica | Apagado | Cuesta un 8 % de FPS. Sin un cierre real que analizar |
| Modo estable | Apagado | Sin probar |
| Cambios seguidos de calidad de FSR en uno | Activado (`LARP_UPSCALER_SETTLE_MS`) | Sin probar |
| XeSS y DittoSR como escaladores | Se eligen en el lanzador | Sin medir |
| Contador de FPS (F9) | Se elige | En uso |
| Protecciones contra cierres | Activado | Ver [estabilidad](source/docs/hntr-estabilidad.md) |
| Corrección de cuadros oscuros al sol | Activado | No tiene interruptor |
| Luz en varios hilos sincronizada (`LARP_LIGHTING_3WAY_SYNC`) | Activado (`past46`) | Probado |
| Volcado pequeño tras un cierre (`LARP_CRASH_MINIDUMP`) | Activado | Se queda en tu equipo |
| Anti-Lag 2 | Apagado | Cuesta un 1 % de FPS reales; latencia sin medir |
| Cuadros reales en cola (`LARP_FG_REAL_AHEAD`) | Apagado | Sin errores, sin mejora demostrada |
| Luz con vista propia (`LARP_LIGHTING_OWN_VIEW`) | Apagado | Sin diferencias a la vista |
| Cristal bajo el agua (`LARP_WATER_GLASS`) | Apagado | Efecto sin ver |
| Guiones a 60 FPS sin límite (`LARP_SCRIPT_RATE`) | Apagado | Sin probar |
| FSR Ray Regeneration | Apagado | **Experimental**: fallo de imagen y 17 % menos de FPS reales |
| Path tracing | No está | Apartado: [por qué](source/docs/hntr-path-tracing.md) |
| MVFG | Retirado | Funciona como FSR ×2 |

## Ajustes y teclas

Los ajustes se cambian en la página **Ajustes** del lanzador, con el juego cerrado, o con **F10** dentro del juego. Se guardan en `lmb.toml`. Algunos solo valen desde el siguiente arranque.

| Tecla | Qué hace |
|---|---|
| F9 | Contador de FPS: apagado, simple o completo; los dos últimos, con uso de la gráfica |
| F10 | Ajustes dentro del juego; libera el ratón |
| Mayús+F10 | Menú clásico |
| Alt+Intro | Ventana sin bordes |
| Alt+Tab | Libera el ratón |

La distribución de mando, teclado y ratón está en [controles](source/docs/controls-and-input.md) (documento heredado, en inglés). En HNTR los controles se leen de `lmb.toml`, no de `bindings.ini`.

Los interruptores `LARP_…` son variables de entorno. Se pueden escribir en `lmb.toml`:

```toml
[overrides]
LARP_WATER_GLASS = "1"
```

### Ajustes nuevos de la 1.2.0

| En el lanzador | En `lmb.toml` | Valores (primero, de fábrica) | Notas |
|---|---|---|---|
| Texturas para tu resolución | `[graphics] screen_res_textures` | `false`, `true` | No está en F10 |
| Distancia de árboles | `[graphics] tree_distance` | `1x`, `1.5x`, `2x` | No está en F10 |
| Calidad del trazado de rayos | `[graphics] rt_quality` | `custom`, `performance`, `balanced`, `quality`, `ultra` | También en F10 |
| Límite en pausa y mapa | `[display] menu_fps_limit` | `0` (sin tope) a `240` | Se propone 60 |
| Guardar diagnóstico de cierres | `[diag] gpu_crash_details` | `false`, `true` | Cuesta un 8 % de FPS |
| Modo estable | `[diag] safe_mode` | `false`, `true` | También como botón, para una sola partida |

Todos se aplican al abrir el juego.

Escalones de «Calidad del trazado de rayos». `custom` respeta los ajustes sueltos; con cualquier otro, el motor pone estos sin cambiar el archivo:

| | `performance` | `balanced` | `quality` | `ultra` |
|---|---|---|---|---|
| Iluminación global | `Medium` | `High` | `High` | `Ultra`, con trazado Ultra |
| Reflejos | `Low` | `Medium` | `High` | `Ultra` |
| Estructura de trazado (BVH) | `High` | `High` | `Ultra` | `Ultra+` |
| Sombras con rayos, sol / locales | `Low` / `Low` | `Low` / `Low` | `Low` / `Low` | `Low` / `Low` |
| Acabado de reflejos | apagado | nítido | nítido | nítido |
| Sombras lejanas completas | no | no | no | no |

Detalle: [latencia](source/docs/hntr-latencia.md), [estabilidad](source/docs/hntr-estabilidad.md) y [FSR y Ray Regeneration](source/docs/hntr-fsr-y-ray-regeneration.md).

## Dónde se guarda cada cosa

Todo está dentro de la carpeta de HNTR. Se puede mover entera.

| Qué | Dónde |
|---|---|
| Ajustes | `lmb.toml` |
| Partidas | `data\<título>\saves` |
| Copias de partidas del lanzador | `data\<título>\save-backups` |
| Informe de cierres y volcado | `data\<título>\crashes.log`, `crash.dmp` |
| Registros de las cinco últimas partidas cerradas por error | `logs\crashed-session` y `crashed-session-2` a `-5` |
| Registro de arranque | `larp-startup.log` |
| Otros registros | `logs` |
| Shaders preparados | `cache\baked` |
| Datos de la ventana del lanzador | `cache\lanzador` |
| Texturas preparadas | `packs` |
| Mods | `mods` |

`<título>` es el identificador del juego, un código de ocho caracteres.

## Defectos conocidos

- **Cierre de la gráfica sin causa conocida** (`0x887A0006`): ocurrió una vez con la 1.1.0, jugando. No se sabe si es de HNTR, del controlador o del equipo. Ver [problemas frecuentes](#problemas-frecuentes) para encender el diagnóstico.
- **Sombras lejanas completas con rayos** (`rt_distant_full`, experimental, en F10): con el sol bajo dibujan bloques rectangulares de luz a lo lejos. Ningún escalón las enciende.
- **Sombras del sol con rayos en `Medium` o más** (ajustes sueltos): desaparece la mancha de sol que entra por una ventana (visto en la 1.1.0). Los escalones de «Calidad del trazado de rayos» las dejan en `Low`.
- **Objetos que aparecen de golpe mientras carga** tras un salto de posición: muros, árboles y hierba. No hay ajuste que lo corrija. No se ha visto conduciendo ni a pie, porque no se ha capturado así.
- **Sombras de coches que desaparecen de un cuadro al siguiente** al acercarse a la cámara, visto con la cámara automática de VIrage (1.1.0). Causa sin comprobar.
- **Ray Regeneration estropea un reflejo:** en un cristal que hace de espejo, de día, la ventana reflejada sale apagada, violeta y con bordes rotos. Se repite siempre. Cuesta además un 17 % de FPS reales (de 43,6 a 36,1).
- **El 1 % más lento no llega a 35 FPS reales** en la ciudad (33) ni en los recorridos rápidos (28 a 29).
- **Tirones a gran velocidad:** en el recorrido a 220 km/h el peor cuadro llegó a 59 ms, frente a 25 a 46 ms en el resto.
- **`bindings.ini` no se aplica.**
- **El contador pasó de simple a completo** dos veces sin intención aparente. Sin confirmar si fue una pulsación de F9.
- **Una protección de guiones evita el cierre, pero no asegura que la misión termine.** Si se queda parada, carga una partida anterior.
- **No hay actualizador automático.**

## Problemas frecuentes

| Problema | Qué hacer |
|---|---|
| El botón dice **Preparar** otra vez, o la preparación quedó a medias | Púlsalo: sigue donde se quedó. Comprueba el espacio libre |
| Faltan archivos al compilar | Copia en la carpeta de destino los [componentes](#componentes-que-no-están-en-el-repositorio) que indique el mensaje |
| La imagen se ve mal después de cambiar HDR | **Sistema → Volver a preparar** |
| El juego se cierra | Mira **Sistema → Último registro**, `larp-startup.log` y `data\<título>\crashes.log` |
| Se cierra por un fallo de la gráfica | Inicio ofrece **Abrir en modo estable**: 40 FPS reales como mucho, 60 en menús, sin Ray Regeneration y solo para esa partida: no cambia tus ajustes. Puede dejar algo de geometría sin dibujar. No arregla un overclock inestable |
| Hay que averiguar la causa de un cierre | Enciende **Guardar diagnóstico de cierres**, juega **sin** modo estable y, tras el cierre, vuelve a abrir HNTR: el registro queda en `logs\crashed-session`. Al arrancar, `play.log.err` debe decir `device-removed data on` |
| Se cierra después de instalar un mod | Desactívalo en **Mods** y, si hace falta, restaura la copia en **Partidas** |
| Van pocos FPS reales | Apaga Ray Regeneration (de 36,1 a 43,6 en las pruebas). FSR Equilibrado da un 7 % más que Calidad y Rendimiento un 13 % más |
| Cristales negros vistos desde debajo del agua | `LARP_WATER_GLASS = "1"` |
| Ray Regeneration no hace nada | Falta su DLL en `bin\fsr` o no es la versión 1.2.x. El registro dice el motivo |

Antes de compartir `crash.dmp` o un registro, revísalo: puede contener datos de tu equipo.

## Preguntas

**¿Trae el juego?** No.

**¿Funciona en NVIDIA, Intel o Linux?** No es un objetivo y no se ha probado. HNTR es solo para AMD en Windows 11.

**¿Qué FPS de las tablas son los que dibuja el juego?** Los «reales». Los «mostrados» incluyen los cuadros generados.

**¿Puedo mover la carpeta?** Sí. Los datos van con ella.

**¿Tiene path tracing?** No. Se probó y se apartó: [por qué](source/docs/hntr-path-tracing.md). Sin fecha.

**¿Por qué no hay generación ×3?** La DLL de AMD solo entrega un cuadro generado, y el generador propio (MVFG) dejaba fantasmas. [Detalle](source/docs/hntr-fsr-y-ray-regeneration.md).

**¿Y mis partidas si reinstalo?** El guion de compilación conserva partidas, ajustes, mods y texturas. Aun así, crea antes una copia en **Partidas**.

## Compilar

Necesitas Visual Studio 2022 con C++, el SDK de Windows, Rust (la versión se elige sola con `rust-toolchain.toml`), Node.js, pnpm, Git y PowerShell 7.4 o posterior. Desde `source`:

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Juego 'D:\Juegos\MiJuego'
```

Compila, instala en esa carpeta, prepara el juego y borra los archivos intermedios. Conserva tus partidas, ajustes, mods y texturas. El procesador se detecta solo; `-Cpu` lo cambia.

### Componentes que no están en el repositorio

Los necesarios deben estar ya en la carpeta de destino:

| Archivo | Origen |
|---|---|
| `dstorage.dll`, `dstoragecore.dll` | [DirectStorage 1.3.0](https://www.nuget.org/packages/Microsoft.Direct3D.DirectStorage/1.3.0) |
| `D3D12\D3D12Core.dll` | [DirectX 12 Agility SDK](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12) |
| `SDL3.dll` | [SDL 3](https://github.com/libsdl-org/SDL/releases) |
| `bin\fsr\*_dx12.dll` | [AMD FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) |
| `bin\xess\*.dll` (opcional) | [Intel XeSS](https://github.com/intel/xess/releases) |
| `bin\fsr\amd_fidelityfx_denoiser_dx12.dll` (opcional, Ray Regeneration) | El mismo SDK, etiqueta `v2.4.0`; [detalle](source/docs/hntr-fsr-y-ray-regeneration.md#dll) |

Las reglas para cambiar y probar el código están en [AGENTS.md](source/AGENTS.md).

## Organización del código

| Carpeta | Contenido |
|---|---|
| `source/launcher-hntr` | El lanzador (Tauri, TypeScript y Rust) |
| `source/launcher` | La biblioteca que usa: arranque, preparación, partidas y mods |
| `source/crates`, `source/apps` | El motor |
| `source/tools` | Conversor y preparador de texturas |
| `source/docs` | Documentación técnica; la que no empieza por `hntr-` es heredada, en inglés, y describe otro lanzador |

Lo pendiente está en el [plan de mejoras](source/docs/hntr-plan-mejoras.md).

## Créditos y licencia

HNTR parte de LarpMoreBetter 0.9.1, basado en larp-frontier de CuddlyBlanket. El contador de FPS viene de VODKA y el diseño del lanzador, de Vodka Continued, ambos de skuza y colaboradores. Las protecciones contra cierres vienen de Suspect y sus fuentes; parte de la distancia de árboles, de Coroq. La lectura de la gráfica usa la interfaz ADLX de AMD. La lista completa está en [CREDITS.md](source/CREDITS.md).

Se distribuye bajo la [GPL 3.0 o posterior](LICENSE.md). Los componentes de terceros conservan sus propias licencias. No tiene relación con AMD, Microsoft ni con los autores de ningún juego.
