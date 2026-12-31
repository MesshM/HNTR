# Problemas y preguntas

## Problemas frecuentes

| Problema | Qué hacer |
|---|---|
| El botón dice **Preparar** otra vez, o la preparación quedó a medias | Púlsalo: sigue donde se quedó. Comprueba el espacio libre |
| Faltan archivos al compilar | Copia en la carpeta de destino los [componentes](../../README.md#componentes-que-no-están-en-el-repositorio) que indique el mensaje |
| La imagen se ve mal después de cambiar HDR | **Sistema → Volver a preparar** |
| El juego se cierra | Mira **Sistema → Último registro**, `larp-startup.log` y `data\<título>\crashes.log` |
| Se cierra por un fallo de la gráfica | Inicio ofrece **Abrir en modo estable**: 40 FPS reales como mucho, 60 en menús, sin Ray Regeneration y solo para esa partida: no cambia tus ajustes. Puede dejar algo de geometría sin dibujar. No arregla un overclock inestable |
| Hay que averiguar la causa de un cierre | Enciende **Guardar diagnóstico de cierres**, juega **sin** modo estable y, tras el cierre, vuelve a abrir HNTR: el registro queda en `logs\crashed-session`. Al arrancar, `play.log.err` debe decir `device-removed data on` |
| Se cierra después de instalar un mod | Desactívalo en **Mods** y, si hace falta, restaura la copia en **Partidas** |
| Van pocos FPS reales | Apaga Ray Regeneration (de 36,1 a 43,6 en las pruebas). FSR Equilibrado da un 7 % más que Calidad y Rendimiento un 13 % más |
| Cristales negros vistos desde debajo del agua | `LARP_WATER_GLASS = "1"` |
| Ray Regeneration no hace nada | Falta su DLL en `bin\fsr` o no es la versión 1.2.x. El registro dice el motivo |

Antes de compartir `crash.dmp` o un registro, revísalo: puede contener datos de tu equipo.

## Defectos conocidos

- **Cierre de la gráfica sin causa conocida** (`0x887A0006`): ocurrió una vez con la 1.1.0, jugando, y otra al medir la 1.3.0 con «PC Calidad», a los 42 segundos de abrir el juego. Con la 1.4.0, dos veces en unos 28 arranques, y con la 1.5.0, una en nueve; siempre a los 40 segundos, con DirectX 12. No depende de `LARP_PTLAS`, que ya estaba apagado. No se sabe si es de HNTR, del controlador o del equipo. Ver [problemas frecuentes](#problemas-frecuentes) para encender el diagnóstico.
- **Cuelgue de la gráfica con Vulkan** (1.5.0, experimental): una vez en diez arranques, en la prueba de rendimiento, al saltar de una tormenta a un interior. Causa sin conocer. El registro es `logs\vulkan.log`.
- **Sombras lejanas completas con rayos** (`rt_distant_full`, experimental, en F10): con el sol bajo dibujan bloques rectangulares de luz a lo lejos. Ningún escalón las enciende.
- **Sombras del sol con rayos en `Medium` o más** (ajustes sueltos): desaparece la mancha de sol que entra por una ventana (visto en la 1.1.0). Los escalones de «Calidad del trazado de rayos» las dejan en `Low`.
- **Objetos que aparecen de golpe mientras carga** tras un salto de posición: muros, árboles y hierba. No hay ajuste que lo corrija. No se ha visto conduciendo ni a pie, porque no se ha capturado así.
- **Sombras de coches que desaparecen de un cuadro al siguiente** al acercarse a la cámara, visto con la cámara automática de VIrage (1.1.0). Causa sin comprobar.
- **Ray Regeneration estropea un reflejo:** en un cristal que hace de espejo, de día, la ventana reflejada sale apagada, violeta y con bordes rotos. Se repite siempre. Cuesta además un 17 % de FPS reales (de 43,6 a 36,1).
- **El 1 % más lento no llega a 35 FPS reales** conduciendo por la ciudad (unos 28) ni en interiores (unos 33).
- **«Arreglos de misiones»** (1.4.0): sin probar jugando. Haz copia de la partida antes de encenderlo.
- **Tirones a gran velocidad:** en el recorrido a 220 km/h el peor cuadro llegó a 59 ms, frente a 25 a 46 ms en el resto.
- **`bindings.ini` no se aplica.**
- **El contador pasó de simple a completo** dos veces sin intención aparente. Sin confirmar si fue una pulsación de F9.
- **Una protección de guiones evita el cierre, pero no asegura que la misión termine.** Si se queda parada, carga una partida anterior.
- **No hay actualizador automático.**

## Preguntas

**¿Trae el juego?** No.

**¿Funciona en NVIDIA, Intel o Linux?** No es un objetivo y no se ha probado. HNTR es solo para AMD en Windows 11.

**¿Qué FPS de las tablas son los que dibuja el juego?** Los «reales». Los «mostrados» incluyen los cuadros generados.

**¿Puedo mover la carpeta?** Sí. Los datos van con ella.

**¿Tiene path tracing?** No. Se probó y se apartó: [por qué](hntr-path-tracing.md). Sin fecha.

**¿Por qué no hay generación ×3?** La DLL de AMD solo entrega un cuadro generado, y el generador propio (MVFG) dejaba fantasmas. [Detalle](hntr-fsr-y-ray-regeneration.md).

**¿Y mis partidas si reinstalo?** El guion de compilación conserva partidas, ajustes, mods y texturas. Aun así, crea antes una copia en **Partidas**.
