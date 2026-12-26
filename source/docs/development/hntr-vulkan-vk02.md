# VK-02 · Decisiones y carencias

[Plan](hntr-vulkan-tareas.md) · [Estudio](hntr-vulkan.md) · [Prototipo](../../../experiments/vk-probe/README.md) · [Integraciones](hntr-vulkan-integraciones.md)

Resultados en una RX 9060 XT, controlador AMD 26.12.1, Windows 11, con datos sintéticos. Ningún otro equipo probado. Cero errores y advertencias de validación Vulkan con sincronización activada. El juego no se ha abierto y el código del motor no cambia. Registro local en Checks/vk-02.log.

## Memoria

**Decisión** — Directorio de páginas de 64 KiB, igual que en `larp-gpu/src/memory.rs`, con dirección de dispositivo (`bufferDeviceAddress`) en cada entrada. El índice de descriptor da los mismos resultados y queda como alternativa. No se habilita ninguna extensión de dispositivo.

- 302 932 operaciones resueltas en la GPU frente a un modelo de CPU: lecturas sin alinear, cruces entre copias, alias, huecos y direcciones fuera del directorio. Coinciden resultados, páginas en fallo y todos los bytes de las copias.
- Escrituras concurrentes de 1, 2 y 4 bytes: exactas con `atomicAnd`/`atomicOr` y con escritura nativa de 8 bits. Leer, modificar y escribir sin atómicos perdió entre 3 300 y 4 100 bytes de 50 003. No usar esa forma.
- Reutilización: 48 buffers sucesivos sobre el mismo bloque con cuatro rondas en cola, directorio cambiado desde la GPU y destrucción tras el semáforo de línea temporal. Sin bytes antiguos.

Medianas de 15 muestras, en microsegundos, sin capa de validación:

| Tamaño | Subir con staging (CPU + copia GPU) | Escribir en local visible (CPU) | Leer en shader: local / local visible / memoria del PC | Volver a CPU: copia + caché / lectura directa |
| --- | --- | --- | --- | --- |
| 64 KiB | 2 + 5 | 3 | 10 / 13 / 21 | 4 + 5 / 2 457 |
| 1 MiB | 40 + 40 | 49 | 13 / 17 / 39 | 41 + 58 / 25 608 |
| 16 MiB | 767 + 595 | 780 | 36 / 115 / 656 | 593 + 855 / 433 978 |
| 128 MiB | 6 265 + 4 725 | 6 267 | 775 / 772 / 7 171 | 4 700 + 6 554 / sin medir |

Escribir directo ahorra la copia de GPU. A 16 MiB el shader lee más despacio la memoria visible, así que los datos leídos muchas veces por cuadro conviene copiarlos a memoria local. Nunca leer con la CPU la memoria local visible. Son microensayos: no predicen FPS.

## SPIR-V

**Decisión** — Adaptar `pengvin-shader` en lugar de escribir un emisor nuevo para la IR de HNTR.

| | larp-shader | pengvin-shader |
| --- | --- | --- |
| Entrada | GFX10 dentro de DXBC | La misma |
| Salida | DXIL, unido a la IR en `emit` | SPIR-V, con IR y optimizaciones propias |
| Tamaño de `ir` + emisor | unas 80 000 líneas | unas 88 000 líneas |
| Dependencias | blake3, zlib-rs, thiserror, windows | bumpalo, sha2, smallvec, zlib-rs, thiserror |
| Compilador | 1.98.1 | Declara 1.100, compila y funciona con 1.98.1 |

- Ocho programas GFX10 (cálculo, imagen, vértice y fragmento, en wave32 y wave64) ejecutados y comprobados contra Rust: constantes por puntero y por V#, límite de buffer, número de carril, primer carril, descriptores de imagen leídos de memoria del juego e interpolación con perspectiva. Los enteros y texels son exactos. La interpolación difiere 1,2e-7 como máximo.
- El traductor supone la memoria del juego en un bloque contiguo. HNTR la reparte en copias. [directory.patch](../../../experiments/translator-study/directory.patch) añade la búsqueda en el directorio dentro de `card_ptr`, por donde pasan los accesos probados. Los mismos ocho programas dan el mismo resultado con páginas dispersas y direcciones de más de 32 bits.

## Presentación

**Decisión** — Cadena nativa `VK_KHR_swapchain` sobre superficie Win32, SDR `B8G8R8A8` y HDR10 `A2B10G10R10` con ST 2084.

- Imagen leída de la propia cadena y comparada píxel a píxel (salvo 1,5 píxeles junto a los bordes) tras cambiar de tamaño, minimizar, restaurar, pasar a pantalla completa sin bordes, entrar y salir de HDR y recrear 30 cadenas seguidas. Diferencia máxima de un nivel de color.
- HDR probado con el monitor en modo HDR, a 1920×1080. Los valores enviados son correctos. El aspecto en pantalla necesita revisión visual.
- Tras cambiar el tamaño, el controlador responde «subóptima» en vez de «caducada». El motor debe recrear la cadena en ambos casos. Minimizada, la superficie mide cero y no se dibuja.

## Integraciones

**Decisión** — En Vulkan solo hay FSR, tanto para escalar como para generar cuadros. DLSS y XeSS se quedan en DX12. Detalle en [integraciones](hntr-vulkan-integraciones.md).

- Las DLL Vulkan firmadas por AMD, de la revisión que HNTR ya fija, funcionan en la RX 9060 XT: escalado 4.1.2 y generación 4.0.2.
- Escalado de 1707×960 a 2560×1440 sobre una escena sintética: 33,1 dB en quieto y 31,9 dB en movimiento, frente a 26,8 y 28,0 dB de un estirado bilineal. 3,2 ms de GPU.
- Generación a 2560×1440: el cuadro intermedio queda a 31,0 dB del exacto, frente a 17,4 dB de mezclar los dos cuadros. 4,0 ms de GPU.
- Se manejan como ya hace HNTR en DX12, sin la cadena de reemplazo de AMD. Así basta una cola. Las cuatro colas solo hacen falta con esa cadena.
- Las bibliotecas miran lo que la tarjeta admite, no lo que la aplicación habilitó. Hay que habilitar `VK_KHR_cooperative_matrix`, `VK_EXT_shader_float8`, `VK_AMD_device_coherent_memory`, `VK_EXT_shader_image_atomic_int64` y `VK_KHR_compute_shader_derivatives`.
- Con la capa de validación, los shaders internos de AMD producen avisos (formatos, `SPV_NV_cooperative_matrix2`). Ninguno procede de las llamadas de HNTR. Separarlos al validar el motor.
- Sin probar: escena del juego, HDR, interfaz, máscaras, ritmo de presentación y comparación con DX12.

## Carencias que pasan a las siguientes tareas

- **Sin paridad.** XeSS FG no tiene ruta Vulkan. No declarar paridad visual ni de funciones.
- **Escrituras a páginas sin copia.** Resuelto en VK-03: las lecturas y los atómicos dan 0, las escrituras van a una página de descarte y el fallo se anota.
- **Accesos del traductor sin probar con páginas dispersas.** Buffers con formato, atómicos, mallas, tablas de código y rayos. Un acceso de varias palabras que cruza dos copias ya se divide y está probado. Cubrir el resto en VK-04.
- **Reemplazos.** Los programas de `shader-replace` son DXIL y no sirven en Vulkan. Inventario en VK-04.
- **Tamaño de subgrupo.** El controlador no admite exigirlo en vértices. Los grupos de 8×8 no admiten la opción de subgrupos completos.
- **Coste del directorio** en programas grandes sin medir.
- **FSR con cuadros del juego** sin probar. Ver integraciones.
