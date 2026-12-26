# HNTR Vulkan · plan de trabajo

[Estudio técnico y mapa del código](hntr-vulkan.md) · [Arquitectura](architecture.md) · [Caché](shader-cache.md#hntr-vulkan)

**Estado actual** — El juego funciona en Vulkan a través de vkd3d-proton, elegido el 2026-12-26 en lugar de reescribir el motor. [Cómo funciona, pruebas y medidas](hntr-vulkan-vkd3d.md). Es experimental y va más lento que DX12, que sigue siendo el valor inicial. VK-01 a VK-04 describen el motor propio, que queda como experimento aparte y no dibuja el juego. Cada casilla exige evidencia reproducible y una comprobación de que DX12 sigue funcionando. Conservar los informes privados fuera del código y de los paquetes.

## VK-00 · Inventario y punto de partida

- [x] Localizar el código de HNTR, el lanzador, la referencia PengVIn y las rutas DX12 afectadas.
- [x] Confirmar con vulkaninfo la GPU, el controlador, la superficie Win32, las colas, las características de subgrupos y RT.
- [x] Identificar diferencias de Rust, dependencias de Mesa, herramientas ausentes, cachés y riesgos de FSR y XeSS.
- [x] Crear una copia de desarrollo versionada de las fuentes y registrar un punto de control reproducible. Excluir binarios, target, node_modules, datos y cachés. Punto de control local HNTR-0.9.2-vk01-source.zip en Checks con sumas SHA-256, sin historial Git.
- [ ] Preparar control DX12 con cámara repetible. Hecho para tiempos con la misma partida ([medidas](hntr-vulkan-vkd3d.md#rendimiento)). Falta la referencia visual del mismo instante. Texto original: configuración fija, identificación del binario, ruta y cámara repetibles. Registrar tiempos sin capturas y referencias visuales aparte antes de comparar.

## VK-01 · Primer prototipo sin abrir el juego

**Objetivo** — Diagnóstico independiente de Windows x64. [Prototipo reproducible](../../../experiments/vk-probe/README.md) en HNTR/experiments/vk-probe. En la Radeon coincidieron 8580 valores por API en 10 casos con guardas intactas, sin errores ni advertencias de validación Vulkan. Las tres pruebas unitarias pasaron.

- [x] Comprobar Rust y MSVC, fijar dependencias y preparar las capas de validación, glslang o glslc y spirv-val. Distinguir herramientas de desarrollo de requisitos del usuario final.
- [x] Crear instancia, seleccionar la Radeon por LUID y consultar capacidades por dispositivo, etapa, formato y familia. Probar también dispositivo no apto y cargador ausente con datos simulados.
- [x] Crear dispositivo y una sola cola. Subir un patrón de enteros, copiarlo, sincronizar y leerlo de vuelta. Incluir tamaños no alineados a grupo y una segunda ejecución tras recrear recursos.
- [x] Ejecutar un kernel propio de transformación de enteros sobre 1, 63, 64, 65 y 4097 elementos. Comparar cada resultado con CPU y el mismo kernel D3D12. Vigilar bytes de guarda y tiempos de espera.
- [x] Registrar API solicitada y efectiva, características habilitadas, resultado y mensajes de validación. Liberar recursos sin tocar las cachés de juego.

**Salida** — Cero diferencias en enteros y bytes de guarda, cero errores de validación, fallo explicado en equipos incompatibles. Conservar el prototipo como prueba de regresión.

## VK-02 · Resolver los riesgos de viabilidad antes de ampliar el motor

Completado en la RX 9060 XT con datos sintéticos. [Decisiones, medidas y carencias](hntr-vulkan-vk02.md).

- [x] **Memoria**. Probar traducción de direcciones a buffer y desplazamiento con alias, escrituras parciales concurrentes, reutilización de memoria y lecturas de retorno. Comparar memoria local visible con staging. Demostrar que funciona sin extensiones privadas de Mesa.
- [x] **SPIR-V**. Comparar representaciones intermedias y dependencias de pengvin-shader y larp-shader. Elegir adaptador o emisor tras validar un cálculo, un vértice y un fragmento. Incluir pruebas de descriptores, constantes y tamaños de subgrupo.
- [x] **Presentación**. Crear superficie Win32, dibujar un triángulo sintético y recuperar su imagen. Probar cambio de tamaño, minimizar, restaurar, pantalla completa sin bordes, HDR y recreación de la cadena de presentación.
- [x] **Integraciones**. FSR ejecutado en Vulkan con datos sintéticos. [Informe](hntr-vulkan-integraciones.md). Verificar interfaces y licencias disponibles para reescalado, generación de cuadros y telemetría. Documentar coste y riesgos de interoperabilidad si no existe ruta Vulkan adecuada.

**Salida** — Registrar decisiones y carencias por área. Si falta una vía correcta de memoria o de traducción, resolverla en el prototipo antes de integrar. Si falta una función visual, etiquetar la limitación y bloquear la declaración de paridad.

## VK-03 · Integración mínima y cachés aisladas

- [x] Añadir un módulo opcional con selección de API anterior a la inicialización de GPU. Mantener DX12 por defecto. Probar compilación habitual sin SDK Vulkan y compilación experimental.
- [x] Definir contratos de recursos, descriptores, sincronización y envío por lote. Conservar la interfaz del juego. Instrumentar grabación, esperas de CPU, tiempos GPU, profundidad de cola y trabajo descartado.
- [x] Completar el directorio del traductor con página de descarte y nota de fallos. Dentro del motor, en `crates/larp-spirv` y `larp-vulkan/src/title.rs`.
- [x] Conectar una primera operación de cómputo real reproducible. Verificar salida por lectura de retorno en ambos motores y en un control sin cambios.
- [x] Conectar preparación externa y creación en tiempo real al mismo emisor y a las mismas claves. Probar arranque frío en directorio vacío aislado, reinicio caliente y caché corrupta con recuperación selectiva.

**Hecho** — Crate `crates/larp-vulkan`, característica `vulkan` de Cargo, apagada por defecto. Registro local en Checks/vk-03.log.

- `vodka run --gpu-api dx12|vulkan`, por encima de la variable `LARP_GPU_API`. Sin indicar nada, DX12. Pedir Vulkan se detiene con una explicación antes de cargar el juego o los mods, y nunca pasa a DX12 en silencio. La compilación normal no contiene Vulkan ni necesita su SDK.
- Contratos: `Device`, `Buffer` por lugar, `Kernel`, `Batch` con barreras deducidas de lo que se lee y escribe, y `Queue` con semáforo de línea temporal. Mide grabación, espera, tiempo de GPU, cola más profunda y trabajo rechazado. Un lote vacío o con trabajo perdido es un error.
- Primera operación: el destilado de texturas del motor, con su mismo HLSL. Nueve casos y 3 944 448 bytes iguales en CPU, DX12 y Vulkan.
- Probar con `cargo run -p larp --features vulkan -- vulkan-check`. El ejecutable necesita al lado la carpeta D3D12, y FSR en `LARP_FSR_PATH` o en la carpeta fsr.
- `crates/larp-spirv` es el traductor de PengVIn con el directorio de páginas de HNTR. Procedencia y cambios en su README.
- `vodka prepare-vulkan` traduce los shaders del juego por la misma función, opciones y claves que usará el juego (`larp_vulkan::shaders`), en una carpeta `vulkan` propia. Opciones `--limit`, `--pipelines`, `--from-cache` y `--spirv-val`.
- Prueba de caché con 300 programas en carpeta vacía: frío 300 traducidos en 18,3 s, caliente 0 traducidos en 0,13 s. Con 12 archivos dañados de cuatro formas distintas y la caché del controlador dañada, se rehicieron exactamente esos 12. La salida fue idéntica en las cuatro pasadas.
- No hay todavía creación de pipelines desde el juego, porque el juego no arranca en Vulkan. Lo compartido es la función y la clave, no una partida.

**Salida** — Una operación real coincide en ambos motores. La selección o ausencia de Vulkan no cambia las claves DX12. No se aceptan éxitos con cero trabajo.

## VK-04 · Cobertura gráfica, comandos y ray tracing

- [ ] Cubrir formatos, vistas, render targets, profundidad, mezcla, stencil, MSAA cuando corresponda, filtrado, mipmaps, barreras y transiciones. Verificar color, coordenadas, orientación y profundidad.
- [ ] Cubrir firmas raíz, tablas de descriptores, consultas, comandos indirectos, orden de señales y esperas, cambios de cola, destrucción diferida y presión de memoria. Mantener una ruta de una cola como control.
- [ ] Inventariar programas, variantes, reemplazos y archivos auxiliares. Probar wave32 y wave64 donde corresponda, índices no uniformes, NaN, ceros con signo y operaciones de subgrupo. Informar programas sin equivalencia.
- [ ] Construir y actualizar BLAS/TLAS con geometría de prueba. Validar intersecciones, instancias, máscaras, scratch, compactación, reflejos y sombras con movimiento.
- [ ] Integrar FSR (escalado y generación, únicos en Vulkan), HDR, overlays y ritmo de presentación según la matriz de VK-02. Verificar cambios de modo, entrada, F9/F10 y cierre limpio.

**Avance** — Comprobado en la RX 9060 XT con `vodka vulkan-check` y validación de sincronización, sin errores. Datos sintéticos salvo donde se indica. Detalle en [VK-04](hntr-vulkan-vk04.md).

- Hecho: 53 formatos con su equivalente, 51 de ellos copiados de ida y vuelta, profundidad, stencil, mezcla, 4 muestras, mipmaps, muestreo, consultas de oclusión y dibujo indirecto. BLAS/TLAS con actualización, compactación, instancias y máscaras.
- Hecho con el juego: 25 716 programas traducidos y válidos de 26 151, y lista de los 435 sin equivalencia. Queda abierto el tiempo y la memoria que necesita el compilador de AMD con los mayores.
- Pendiente: conectar todo esto a las listas de comandos del juego, estados completos de pipeline, varias colas, geometría de rayos del juego, FSR y HDR con cuadros reales, overlay y F9/F10. Ninguna casilla se marca hasta tener un recorrido en el juego.

**Salida** — Recorrido reproducible sin omisiones de dibujo, errores de sincronización, pérdidas de dispositivo o diferencias visuales sin explicar. Dejar constancia de cualquier función pendiente.

## VK-05 · Lanzador y uso experimental

- [x] Incorporar selector DirectX 12 / Vulkan experimental en Ajustes, independiente del perfil HNTR. Definir precedencia de CLI, configuración y valor inicial. Localizar texto y mensajes.
- [x] Aplicar la selección a preparación, juego y diagnóstico. Mostrar API efectiva y motivo de indisponibilidad. Ocultar o desactivar opciones específicas de DX12 sin borrar preferencias.
- [ ] Validar instalación portátil, actualización de configuraciones antiguas, perfiles, resumen de sesión y retorno a DX12. No cambiar de API durante una partida.

**Salida** — El usuario puede elegir, reiniciar, comprobar la API activa y volver a DX12 conservando sus datos.

## VK-06 · Rendimiento y decisión

- [ ] Hechas tres pasadas alternas en una escena, sin HDR y con capturas ([medidas](hntr-vulkan-vkd3d.md#rendimiento)). Falta el resto: alternar al menos tres recorridos válidos por backend tras calentamiento equivalente. Fijar escena, cámara, driver, monitor, resolución, RT, HDR, FSR, generación de cuadros, límite de FPS y perfil. Medir arranque y cambios de modo por separado.
- [ ] Registrar por ejecución FPS base, presentados y mostrados, tiempos p50/p95/p99, máximo, pausas por minuto, VRAM, trabajo perdido y esperas. Usar intervalos de cuadro individuales para percentiles globales.
- [ ] Obtener imágenes y clips por separado de referencia, control y candidato. Revisar estabilidad temporal, sombras, reflejos, texturas, interfaz y color. Repetir con AMD RX 6000+ y NVIDIA RTX de 8 GB o más antes de generalizar. Marcar hardware no probado.
- [ ] Evaluar por separado colas adicionales, bibliotecas de pipelines y otras extensiones. Aceptar cada cambio solo con mejora repetible fuera de la variabilidad del control y sin regresión visual o de estabilidad.

**Decisión** — Mantener DX12 como opción predeterminada hasta demostrar paridad y beneficio. Para distribución, exigir también reinicio caliente independiente y pruebas de reversión. No hay una cifra de FPS garantizada.
