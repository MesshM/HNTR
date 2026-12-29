# Path tracing: qué se probó y por qué no está en la 1.2.0

Se probó en el juego el 28-12-2026, con la 1.1.0, VIrage y FSR Calidad ×2. Solo se trazaba la luz indirecta: el sol, las sombras y los reflejos seguían siendo los del juego. Se encendía con variables, sin ninguna opción en el menú.

| Prueba | FPS reales | 1 % más lento | Imagen |
|---|---|---|---|
| Sin path tracing | 43,2 | 34,1 | Correcta |
| `LARP_PT_GI_ONLY`, `LARP_PT_RESERVOIRS`, `LARP_PT_RADIANCE_CACHE` y `LARP_PT_BOUNCE_FULL_ESTIMATOR` | 36,2 | 19,9 | Exteriores bien. Interiores llenos de puntos de colores y motas moradas de noche |
| Lo anterior y `LARP_PT_RETIRE_PROBE_RESOLVE` | 18,4 | 4,8 | Niebla blanca en interiores |

Es una pasada por fila: sirve para descartar, no para dar una cifra fina.

## Por qué salen los puntos

Según el código, falta un filtro:

- Se traza un camino por cada bloque de 2×2 píxeles. Los reservorios **eligen** una muestra entre las de cuadros y vecinos; no las promedian (`pt_reuse_temporal.hlsl`, `pt_reuse_spatial.hlsl`).
- Lo que se enseña es esa única muestra, con una interpolación entre los bloques de alrededor, 3×3 (`pt_reuse_write.hlsl`). No hay filtro de ruido después.
- El peso de la muestra no tiene tope. En un interior oscuro pocos caminos dan con la zona al sol, y el que la encuentra sale muy brillante, del color de lo que tocó, y dura varios cuadros.
- Los valores no válidos sí se descartan, así que no parecen números rotos.

No se ha comprobado pieza a pieza en el juego. Tampoco se sabe por qué cae tanto el 1 % más lento, ni de dónde sale la niebla. Los búferes se reservan una sola vez: no es eso.

## Qué haría falta

1. Un filtro de ruido para la luz difusa, propio o el de AMD con una segunda señal y la distancia de impacto. Poner solo un tope al peso cambiaría los puntos por manchas y oscurecería los interiores.
2. Encontrar la causa de los tirones.
3. Que todo quepa: el modo ya costaba unos 4,5 ms de media sin ese filtro.

No es un arreglo pequeño. Por eso no hay opción de path tracing en la 1.2.0.
