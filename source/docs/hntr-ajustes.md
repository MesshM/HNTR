# Ajustes de HNTR

## Ajustes y teclas

Los ajustes se cambian en la página **Ajustes** del lanzador, con el juego cerrado, o con **F10** dentro del juego. Se guardan en `lmb.toml`. Algunos solo valen desde el siguiente arranque.

| Tecla | Qué hace |
|---|---|
| F9 | Contador de FPS: apagado, simple o completo; los dos últimos, con uso de la gráfica |
| F10 | Ajustes dentro del juego; libera el ratón |
| Mayús+F10 | Menú clásico |
| Alt+Intro | Ventana sin bordes |
| Alt+Tab | Libera el ratón |

La distribución de mando, teclado y ratón está en [controles](controls-and-input.md) (documento heredado, en inglés). En HNTR los controles se leen de `lmb.toml`, no de `bindings.ini`.

Los interruptores `LARP_…` son variables de entorno. Se pueden escribir en `lmb.toml`:

```toml
[overrides]
LARP_WATER_GLASS = "1"
```

### Imagen, rayos, pantalla y diagnóstico

| En el lanzador | En `lmb.toml` | Valores (primero, de fábrica) | Notas |
|---|---|---|---|
| Texturas para tu resolución | `[graphics] screen_res_textures` | `false`, `true` | No está en F10 |
| Distancia de árboles | `[graphics] tree_distance` | `1x`, `1.5x`, `2x` | No está en F10 |
| Tráfico | `[graphics] traffic_density` | `100`, `90`, `75`, `50` % | Al bajarlo hay menos coches en circulación y aparcados |
| Peatones | `[graphics] crowd_density` | `100`, `90`, `75`, `50` % | Al bajarlo hay menos gente en la calle |
| Niebla limpia | `[graphics] fog_smooth` | `false`, `true` | Quita el rayado de la niebla y el humo |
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

Detalle: [latencia](hntr-latencia.md), [estabilidad](hntr-estabilidad.md) y [FSR y Ray Regeneration](hntr-fsr-y-ray-regeneration.md).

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
| Protecciones contra cierres | Activado | Ver [estabilidad](hntr-estabilidad.md) |
| Corrección de cuadros oscuros al sol | Activado | No tiene interruptor |
| Luz en varios hilos sincronizada (`LARP_LIGHTING_3WAY_SYNC`) | Activado (`past46`) | Probado |
| Volcado pequeño tras un cierre (`LARP_CRASH_MINIDUMP`) | Activado | Se queda en tu equipo |
| Anti-Lag 2 | Apagado | Cuesta un 1 % de FPS reales; latencia sin medir |
| Cuadros reales en cola (`LARP_FG_REAL_AHEAD`) | Apagado | Sin errores, sin mejora demostrada |
| Luz con vista propia (`LARP_LIGHTING_OWN_VIEW`) | Apagado | Sin diferencias a la vista |
| Cristal bajo el agua (`LARP_WATER_GLASS`) | Apagado | Efecto sin ver |
| Guiones a 60 FPS sin límite (`LARP_SCRIPT_RATE`) | Apagado | Sin probar |
| FSR Ray Regeneration | Apagado | **Experimental**: fallo de imagen y 17 % menos de FPS reales |
