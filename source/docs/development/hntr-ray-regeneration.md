# FSR Ray Regeneration en HNTR

[Rendimiento](hntr-rendimiento.md) · [Integraciones Vulkan](hntr-vulkan-integraciones.md)

**Decisión.** No se añade por ahora. AMD no lo ofrece en Vulkan y costaría más tiempo de gráfica del que sobra. Revisar si AMD publica una versión para Vulkan.

Es el equivalente de AMD a DLSS Ray Reconstruction: una red que limpia el ruido de los rayos antes del escalado. Datos de la versión 1.2.1, del [manual de AMD](https://gpuopen.com/manuals/fsr_sdk/techniques/denoising/) y su [repositorio](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK).

## Por qué no

- **Vulkan.** La tabla de problemas conocidos de AMD dice que Ray Regeneration no es compatible con Vulkan. Exige DirectX 12 con Shader Model 6.6 y una RX 9000.
- **Coste.** AMD solo publica tiempos de la RX 9070 XT:

| Señales | 960×540 | 1920×1080 | 2560×1440 |
| --- | --- | --- | --- |
| Solo reflejos | 0,71 ms | 2,57 ms | 5,27 ms |
| Reflejos y difusa indirecta | 0,81 ms | 3,08 ms | 6,01 ms |
| Las cuatro de radiancia | 0,99 ms | 3,74 ms | 7,15 ms |

HNTR dibuja a 1712×960. Ahí serían unos 2,1 ms en la RX 9070 XT solo para reflejos. En el escalado de FSR 4, AMD publica que la RX 9060 XT tarda entre 1,7 y 2,6 veces más. **Estimación, no medida: entre 3,5 y 5,5 ms por cuadro**, menos lo que se ahorre al quitar los filtros del juego, que no se ha medido.

## Qué haría falta

Sin probar. Sale de leer el código.

- **Ya existe** en `larp-gpu/src/rr` y `rrraw`, hecho para la versión de NVIDIA: albedo, normales, rugosidad, distancia de impacto, cámara, profundidad y movimiento.
- **Falta** la profundidad lineal con signo, el movimiento en profundidad y las normales en formato octaédrico.
- **Lo difícil** es obtener la luz de los reflejos con ruido, sin el color del material y antes de que el juego la filtre y la mezcle.
- Hay informes de terceros de la DLL de DirectX 12 funcionando sobre vkd3d-proton en Linux. No se han comprobado, y en Windows no hay ninguno.
