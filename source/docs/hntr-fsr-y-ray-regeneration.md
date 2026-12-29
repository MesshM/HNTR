# HNTR: auditoría de FSR y FSR Ray Regeneration

SDK oficial: `GPUOpen-LibrariesAndSDKs/FidelityFX-SDK`, etiqueta `v2.4.0` (commit `7539ae8b`). Las DLL llevan firma válida de AMD. El cargador, el escalador y la generación de esa etiqueta son idénticos a los que ya instala HNTR. «En la tarjeta» significa probado en una RX 9060 XT con las DLL de AMD y escenas sintéticas, no en el juego.

## Auditoría

| Entrada | Resultado | Por qué |
|---|---|---|
| Jitter, signo y escala | Correcto | AMD pide el desplazamiento que la proyección da a la imagen, en píxeles, a la derecha y abajo. El motor aplica `[2x, -2y]` y envía `[-x, -y]` (`native/upscaler_vtable.rs`), que es ese desplazamiento en la proyección a derechas del juego. En la tarjeta: 19,95 dB con ese signo y 13,74 dB con el contrario. |
| Secuencia del jitter | Correcta | Pasa por (0,0) una vez por ciclo, cosa que AMD desaconseja, pero rinde igual que su secuencia: 19,95 frente a 19,97 dB en FSR 4. |
| Vectores de movimiento | Sin demostrar | El motor declara píxeles, sin jitter y a resolución interna. Es la textura RG16F del G-buffer (`0x9188b60`). El contenido real solo se ve jugando: `LARP_FSR_AUDIT=1`. |
| Exposición | Correcta | El juego pide exposición automática, que es la que AMD recomienda. |
| Preexposición | Sin demostrar | Se envía 1. No se ha visto que el juego dé otro valor. |
| Máscaras reactiva y de composición | No se envían | Son opcionales. AMD dice que FSR 4 ya no las exige. Sin error que corregir. |
| Reset | Correcto | Se pide al empezar, tras un fallo, tras un cuadro saltado, tras una pausa de más de un segundo y cuando lo pide el juego. En la generación, también con cortes de cámara y tirones. |
| Planos del escalador | Fuera de regla, sin efecto | La muestra de AMD pasa cercano y lejano sin intercambiar; HNTR los intercambia. En la tarjeta la imagen es idéntica bit a bit en FSR 4.1.2 y 3.1.6. |
| Planos de la generación | Correctos | Van como en la muestra. Intercambiarlos no cambia un bit en 4.0.2 ni en 3.1.6, con el flujo óptico ya en marcha (14 cuadros). |
| Profundidad infinita | Correcta hoy | El juego usa 0,15 a 10000, finita. La generación no conoce la marca de infinito; solo importaría si el juego cambiara. |
| Nitidez | Correcta | Entre 0 y 1; a 0, la pasada no se pide. |
| HDR del escalador | Correcto | Color lineal, con la marca HDR que da el juego. |
| PQ y luminancias de la generación | Fuera de regla, sin efecto en la 4.0.2 | AMD pide las de la imagen y HNTR envía 0 a 10000 nits. En la tarjeta, con 14 cuadros, de día y de noche, la 4.0.2 da la misma imagen bit a bit con 290, 400 y 1000 nits. La 3.1.6 solo cambia de noche: el error donde solo ayuda el flujo óptico baja de 1,71 a 1,45. No se cambia porque la RX 9060 XT usa la 4.0.2. |

No había nada demostrado que mejorase la imagen, así que el comportamiento de FSR no cambia.

## Más de un cuadro generado: no funciona

La API de AMD tiene sitio para cuatro salidas y un campo `numGeneratedFrames`, pero `amd_fidelityfx_framegeneration_dx12.dll` 4.0.2.4555 (la oficial, con cargador 2.3.0.4555) solo hace una. Probado en la tarjeta el 28-12-2026, 14 cuadros a 2560×1440 con 24 píxeles de movimiento por cuadro:

| Se piden | Respuesta | Salidas escritas | Instante de la imagen | Tiempo de gráfica |
|---|---|---|---|---|
| 1 | Correcta | 1 | 1/2 | 2,00 ms |
| 2 | Correcta | Solo la primera | 1/2, no 1/3 | 2,00 ms |
| 3 | Correcta | Solo la primera | 1/2, no 1/4 | 2,00 ms |

Da lo mismo con un reinicio tres cuadros antes. No hay error que avise: las demás salidas se quedan como estaban. Por eso HNTR pide siempre una, y FSR se queda en ×2. Prueba: `fsr_asked_for_several_pictures_on_the_card`; conviene repetirla si cambia la DLL.

## MVFG, el generador propio: retirado de las opciones

Hace ×3 de verdad, pero deja fantasmas. Banco `mvfg_against_the_true_pictures_on_the_card` del 29-12-2026: 2560×1440, 14 cuadros, 24 píxeles de movimiento por cuadro (6 en el objeto lento). Error medio frente a la imagen verdadera, en códigos PQ de 10 bits (menos es mejor). En ×3, el peor de los dos cuadros generados:

| Zona | FSR ×2 | MVFG ×2 | MVFG ×3 | MVFG ×3 con `motion` |
|---|---|---|---|---|
| Suelo con vectores | 0,04 | 1,5 | 5,4 | 5,4 |
| Reflejo (sin vectores) | 17,6 | 31,0 | 29,8 | 29,8 |
| Suelo que destapa un objeto cercano | 10,8 | 9,9 | 10,7 | 10,7 |
| Objeto cercano que cruza | 3,2 | 4,5 | 2,1 | 1,8 |
| Bordes de un objeto lento, casi tan lejos como el suelo | 3,1 | 13,8 | 13,7 | 22,8 |
| Sombra | 3,5 | 9,3 | 9,3 | 9,3 |
| Interfaz dentro de la imagen | 20,5 | 37,4 | 35,4 | 35,4 |
| Partículas | 7,7 | 11,1 | 12,3 | 12,3 |
| Imagen entera | 5,5 | 9,3 | 9,8 | 9,8 |
| Tiempo de gráfica | 2,00 ms | 1,08 ms | 2,10 ms | 2,18 ms |

- **En el juego se ve igual:** silueta fantasma detrás de un coche en los cuadros generados de ×3 y detalle roto en ×2; FSR ×2 sale limpio (VIrage, 28-12-2026).
- **Arreglos probados** (`LARP_MVFG_ON`, apagados): `hidden` no cambia nada; `nearer` empeora casi todo; `motion` limpia el suelo destapado, pero borra parte del propio objeto.
- **Decisión:** `MVFG_OFFERED = false` y tope de ×2 (`FG_MOST`), los dos en `larp-settings-core/src/pipeline.rs`. Un `mvfg` o un ×3 guardados se leen y funcionan como FSR ×2. El tope vale también para XeSS.

## Ray Regeneration

### Estado: experimental, apagada

Se activa en el lanzador (o con `LARP_RAY_REGENERATION=1`) y vale desde el siguiente arranque. Tiene dos defectos conocidos:

- **Fallo de imagen:** en la casa de Jason, de día, la ventana reflejada en el cristal de un cuadro sale apagada, violeta y con bordes rotos. Con el filtro del juego sale blanca y limpia. Se repite en todas las pasadas (27-12-2026).
- **Coste:** entre 4 y 5,4 ms por cuadro en una RX 9060 XT. Ciudad, de 41,5 a 33,9 FPS; costa, de 45 a 38; casa, de 44 a 36. Es casi todo del denoiser: trazar a resolución completa apenas cuesta (43,6 frente a 43,7 FPS).

Descartado como causa:
- Los rayos a resolución completa: con `LARP_RR_FULL_RATE=full` y el filtro del juego el reflejo sale bien.
- Quitar el recorte de brillos: con `LARP_RAY_REGENERATION_RAW=0` falla igual.
- El empaquetado de la luz: las pruebas pasan hasta 65408.
- Una escala equivocada en todos los reflejos: el resto del cuadro sale parecido.

Por dónde seguir:
1. Prueba en la tarjeta con un suelo casi espejo y un rectángulo de luz 10, 100 y 1000 veces más brillante que lo que lo rodea, quieto y en movimiento. Las pruebas actuales no cubren ese caso. Consultar también los valores por defecto de `MAX_RADIANCE` y `RADIANCE_CLIP_STD_K`.
2. Si es AMD quien pierde la luz: que `finish` (`denoiser.hlsl`) deje el rayo original en los píxeles casi espejo y mezcle según la rugosidad. Son unas 10 líneas.
3. Si no lo es: mirar el ruido blanco y el muestreo sin sesgo, lo único del trazado que esa pasada no probó.
4. Dar memoria propia a las texturas de los reflejos (`poolheap.rs`, `rr_enabled`), como hacía el motor original. Sin eso las comparte si la memoria de la gráfica aprieta.
5. El coste no tiene recorte simple: AMD no ofrece un modo más barato.

### Cómo funciona

Sustituye los tres pasos del filtro de reflejos opacos del juego: espacial (`0x3596520`), temporal (`0x4d6570`) y desenfoque (`0x4d5d90`). Son los mismos que sustituía LarpMoreBetter 0.9.1, y se comprueban byte a byte antes de tocarlos. Agua y cristal no cambian.

- El cuadro se graba en la misma llamada del juego, así que se sabe si AMD lo ha aceptado antes de omitir nada. Si algo falla, ese mismo cuadro pasa por los tres filtros del juego.
- Al volver al filtro del juego se limpia antes su historial. Si no se puede limpiar, se vuelve a intentar en el cuadro siguiente; mientras, el juego sigue desde la luz de esos mismos rayos ya filtrada por AMD.
- Los rayos usan ruido blanco, distinto en cada cuadro, y muestreo sin sesgo solo mientras AMD filtra. Se decide con el cuadro anterior, porque los rayos se trazan antes: al cambiar de filtro hay un único cuadro con el ruido del otro. Las sombras del sol conservan su ruido.
- En un corte de cámara no se usa nada del historial, tampoco para los píxeles sin rayo.
- AMD recibe cada rayo tal como lo trazó el juego: sin recortar destellos, sin comprimir los brillos y sin mezclarlo con vecinos ni con la imagen anterior. Su documentación (`denoising.md`, 5.1) pide la señal con su ruido y no habla de recortar destellos; su muestra tampoco lo hace. En la tarjeta, con una décima parte de la luz en un rayo de cada 200, el error final es de un 2 %.
- Un rayo tan brillante que no cabe en su formato (infinito) entra como el valor más alto, no como un hueco negro. La idea es de Bionov (petición 554 de larp-more-better, GPL-3.0), vista en Suspect; el código es propio.
- Un píxel sin rayo toma entero el rayo más cercano de la misma superficie, a dos píxeles como mucho. AMD no dice qué hacer con ellos. En la tarjeta, con la cuarta parte sin rayo, el error es de un 1 % así y de un 15 % si se dejan en negro. Si no hay ninguno cerca, AMD no recibe luz ahí, lo trata como otro material y el píxel conserva lo que mostraba.
- La luz va y vuelve en las unidades del juego. AMD admite hasta 65504 y el juego guarda hasta 65408. Con luz 1000 veces mayor queda algo más de ruido (un 3 % en vez de un 0,8 % en una luz lisa); no se corrige porque escalar con la exposición, que cambia, estropearía el historial de AMD.
- Activarlo traza los reflejos a resolución completa y sin descartar superficies rugosas. **Eso cuesta FPS**, además del propio denoiser. AMD publica 2,57 ms a 1080p en una RX 9070 XT para esta señal.
- La luz que da el juego ya viene sin el color de la superficie: no hay que dividir ni multiplicar nada. Es una deducción del código; se confirma mirando metales de color.
- El umbral de desoclusión es 0,02 en vez del 0,01 de AMD. Con 0,01, una carretera a 30 m/s salía más de un tercio demasiado clara en la prueba.

### DLL

Copiar `Kits/FidelityFX/signedbin/amd_fidelityfx_denoiser_dx12.dll` de la etiqueta `v2.4.0` a `bin\fsr`, junto a `amd_fidelityfx_loader_dx12.dll`. SHA-256 `4ca5182d5c8a855441e0c82673716e4776f9afcfadfdb4225d2fc6113b0f853c`, versión 1.2.1.4555. No va en el repositorio. El registro dice qué versión se usa. Solo se acepta la 1.2.1 o una corrección suya (1.2.x); con otra, filtra el juego y el registro dice por qué.

## Interruptores

| Variable | Valores | Por defecto |
|---|---|---|
| `LARP_RAY_REGENERATION` (`graphics.ray_regeneration`) | `1`, `0` | `0`, al reiniciar |
| `LARP_RAY_REGENERATION_DEBUG` | `overview`, o `0` a `11` para una vista | apagado |
| `LARP_RAY_REGENERATION_RAW` | `1`, `0` | `1`; con `0` AMD recibe los rayos recortados y comprimidos, como antes. Solo para comparar |
| `LARP_RR_FULL_RATE` | `auto`, `full`, `grid`, `half` | `auto`: completa solo con Ray Regeneration |
| `LARP_FSR_AUDIT` | `1`, `0` | `0` |

## Pruebas en la tarjeta

`cargo test -p larp-gpu --lib --features larp-formats/bcpack -- --ignored NOMBRE`, con `LARP_FSR_PATH` en la carpeta de las DLL y `D3D12Core.dll` en `deps\D3D12`. El ejecutable de pruebas pide la versión 621 de D3D12: si la DLL es la 620, no hay dispositivo. `LARP_TEST_DEBUG_LAYER=1` activa la capa de depuración. Las de Ray Regeneration piden además `LARP_RAY_REGENERATION=1`, y `a_frame_is_denoised_whole_or_left_to_the_title_on_the_card` se pasa con `LARP_DEFER_LISTS=0` y `=1`.
