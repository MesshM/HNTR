# HNTR Vulkan para Windows · estudio de viabilidad

**Estado** — Diseño experimental. HNTR 0.9.2 r1 sigue ejecutando DirectX 12. La numeración de la siguiente versión queda abierta. [Tareas y criterios de aceptación](hntr-vulkan-tareas.md).

## Decisión inicial

Ya existe el [diagnóstico VK-01 y VK-02](../../../experiments/vk-probe/README.md) separado en Rust para Windows x64. Las [decisiones de VK-02](hntr-vulkan-vk02.md) prevalecen sobre las propuestas de este estudio. Primera prueba de valor real — ejecutar el mismo cálculo en D3D12 y Vulkan con buffers pequeños y comparar cada resultado leído por CPU. Mantener el lanzador y los binarios de uso diario fuera de este experimento hasta tener presentación, sincronización y traducción verificadas.

La pregunta de rendimiento es si la nueva ruta reduce la espera al terminar listas y mejora los tiempos de cuadro en escenas complejas con la misma calidad. Los tirones al recrear FSR, el arranque y el juego estable se medirán por separado. La primera sesión AMD mezcló modos de FSR y escenas. No sirve de control emparejado. El contador `thin_wait_ms` cubre trabajo y esperas de la fase de grabación, sin identificar por sí solo al controlador o la GPU como causa.

## Inventario local verificado

Consulta de solo lectura en Windows 11 Pro, Ryzen 7 5700X, 64 GiB y RX 9060 XT de 16 GB. Repetir tras actualizar el controlador. Desde PowerShell se pueden ejecutar `vulkaninfo --summary` y `vulkaninfo` sin iniciar el juego. Guardar solo campos técnicos y omitir identificadores únicos en informes compartidos.

| Área | Resultado observado | Implicación para el prototipo |
| --- | --- | --- |
| Cargador y adaptador | Instancia 1.4.363, dispositivo 1.4.367, AMD proprietary driver 26.12.1 (LLPC), LUID válido | Proponer Vulkan 1.3 como base del ensayo. Identificar la misma GPU que DXGI por LUID. Consultar y habilitar explícitamente capacidades |
| Superficie | KHR_surface, KHR_win32_surface, KHR_swapchain y espacio HDR10 ST2084 anunciados | Validar formatos y presentación con la ventana real. Iniciar con SDR de diagnóstico y exigir HDR para la comparación final |
| Colas | Familia 0 con 8 colas gráficas, cómputo, transferencia y presentación. Familia 1 con 8 de cómputo y transferencia. Familia 2 con 1 de transferencia | Empezar por una cola gráfica. Redescubrir los índices en cada arranque. No inferir paralelismo físico de estos números |
| Sincronización | timelineSemaphore, synchronization2, dynamicRendering disponibles | Usar valores monotónicos para la vida de los recursos y sincronización de presentación independiente |
| Memoria | Tipos locales visibles a CPU, bufferDeviceAddress, sparseBinding y EXT_memory_budget | Probar staging y mapeo, comprobar tipos permitidos por recurso. La dirección Vulkan se debe resolver explícitamente |
| Recursos | descriptorIndexing, runtimeDescriptorArray, descriptorBindingPartiallyBound, tipos mutables, 256 bytes de push constants, 32 sets enlazables | Definir el contrato de enlaces. Probar índices no uniformes, descriptores ausentes y límites antes de usar tablas grandes |
| Shaders | Subgrupo informado de 64, rango 32–64. Tamaño exigible anunciado en fragmento, compute, task y mesh | Verificar por etapa, con pruebas wave32 y wave64. El tamaño exigible en vértices queda fuera de esta lista |
| RT | accelerationStructure, rayQuery y rayTracingPipeline disponibles | Probar recorridos y geometría dinámica. La disponibilidad no acredita equivalencia de resultados |
| Opcionales | EXT_graphics_pipeline_library, EXT_descriptor_buffer, EXT_device_generated_commands y extensión AMD_anti_lag anunciados | Evaluar uno a uno después de la ruta básica, con consultas de características y alternativas |
| Herramientas | Hay vulkaninfo y vulkan-1.dll. Sin VULKAN_SDK definido, sin spirv-val, glslangValidator o glslc en PATH ni capa Khronos de validación enumerada | Preparar herramientas de desarrollo y comprobar su detección antes de validar. El cargador avisó de capas OBS y RTSS 1.3 durante la consulta 1.4. Registrar capas activas en cada prueba |

El inventario refleja lo que anuncia el controlador. VK-01 ya creó el dispositivo en un proceso aislado con herramientas locales de LunarG 1.4.370.0. Falta la integración en el motor. Referencias de Khronos sobre [habilitación de extensiones](https://docs.vulkan.org/guide/latest/enabling_extensions.html), [superficies Win32](https://docs.vulkan.org/refpages/latest/refpages/source/VK_KHR_win32_surface.html) y [validación](https://docs.vulkan.org/guide/latest/validation_overview.html).

## Dónde intervenir

Rutas relativas a la raíz de este código. El recuento local de archivos Rust con referencias a Direct3D12, ID3D12 o D3D12_ da 117 en larp-gpu. Otras 51 unidades en larp-hle y apps/larp mencionan larp_gpu::. Son coincidencias textuales, incluidas pruebas, y orientan el alcance.

| Entrada actual | Responsabilidad y decisión |
| --- | --- |
| [d3d12x.rs](../../crates/larp-hle/src/modules/d3d12x.rs) → [device.rs](../../crates/larp-gpu/src/device.rs) → [host.rs](../../crates/larp-gpu/src/host.rs) | Conservar la interfaz D3D12.X que ve el juego. Separar la creación del dispositivo anfitrión antes de la primera llamada a D3D12CreateDevice. Inventariar inicializaciones implícitas |
| [list.rs](../../crates/larp-gpu/src/list.rs), [thin.rs](../../crates/larp-gpu/src/list/thin.rs), draw.rs, queue.rs, queues.rs, fence.rs y barriers.rs | Capturar primero una operación pequeña con recursos, rangos, accesos, orden y dependencias. Evitar pasar objetos COM al módulo Vulkan. Medir grabación, espera y envío por separado |
| resource.rs, memory.rs, cardmem.rs, heapfeed/direct.rs, descriptor.rs, root.rs | Resolver dirección del juego a recurso, generación y desplazamiento. Controlar solapamiento, escrituras CPU, alias, coherencia, alineación, residencia, liberación tras finalización y cambios de propietario entre colas |
| [larp-shader](../../crates/larp-shader/src/lib.rs) → [emit](../../crates/larp-shader/src/emit/mod.rs), shader_replace.rs y shader_cache.rs | El emisor actual produce DXIL. Comparar decodificación GFX10 e IR con PengVIn. Diseñar salida SPIR-V con metadatos de enlaces, constantes, LDS, etapa, especialización y subgrupo. Inventariar los reemplazos y sus archivos auxiliares |
| [prepare.rs](../../apps/larp/src/translate/prepare.rs), pipeline/make.rs, created.rs, manifest.rs y blobs.rs | Una misma selección de API, adaptador y clave en preparación y ejecución. Preservar el orden histórico de HNTR cuando haya equivalentes validados |
| rt.rs, bvh.rs, signature.rs y query.rs | Distinguir consultas de rayos de pipelines RT. Comprobar BLAS/TLAS, scratch, actualizaciones, compactación, indirectos, marcas de tiempo y resultados leídos por CPU |
| frame.rs, dxgi.rs, overlay.rs, fsr.rs, fsrfg.rs y [xefg.rs](../../crates/larp-gpu/src/xefg.rs) | Presentación, cambios de ventana, HDR, F9/F10, reescalado, generación de cuadros y ritmo. Las DLL FSR locales indican DX12 y la ruta XeSS FG llama a xefgSwapChainD3D12CreateContext. Verificar alternativas compatibles antes de ofrecer paridad |
| [CLI](../../apps/larp/src/main.rs), launcher/src-tauri/src/config.rs, process/environment.rs, [perfiles](../../launcher/src-tauri/src/platform/windows/hntr.rs), launcher/src/controls.ts y pages/settings/sections.ts | Un solo valor persistido de API, selección antes del inicio, perfil de rendimiento independiente, explicación de opciones incompatibles, estado efectivo en registro, F10 y resumen |

## Qué tomar de PengVIn

En la copia de referencia, `crates/pengvin-gpu/Cargo.toml` depende de `pengvin-vk`. Su `src/vk/context.rs` carga libvulkan.so, consulta vkGetUnifiedMemoryFactsPENGVIN y negocia extensiones. `src/um.rs` incluye rutas RADV y memoria externa mediante OPAQUE_FD. `patches/mesa.patch` pertenece a ese entorno. En Windows hay que diseñar el mapeo sin asumir Mesa parcheado, descriptores de archivo Linux o igualdad de direcciones CPU/GPU.

- Evaluar primero `crates/pengvin-shader/src/lib.rs`, `src/spirv`, `src/ir`, el generador `build.rs` y sus módulos. Comparar el contrato de translate_gfx10_to_spirv con los datos disponibles en HNTR. Probar adaptador pequeño antes de elegir entre reutilizar ese traductor o escribir un emisor para la IR de HNTR.
- Revisar `pengvin-vk/src/vk/commands.rs`, descriptors.rs, graphics.rs, compute.rs, swapchain.rs y `pengvin-vk/src/frame_cost.rs` como referencias de organización y telemetría. Conservar la implementación Win32 de HNTR donde sea independiente de la API.
- HNTR fija Rust 1.98.1 y PengVIn 1.100.1. Ambos manifiestos declaran GPL-3.0-or-later. Probar la compatibilidad por módulo, registrar procedencia y licencias de terceros y conservar los créditos antes de incorporar código. No imponer un cambio global de Rust para el primer ensayo.

## Arquitectura propuesta y límites

Crear primero un proyecto experimental aislado, con carga dinámica de Vulkan y enlaces Rust como ash. Al integrar, compilar una característica opcional de Cargo, desactivada en la distribución de control. Usar un contrato pequeño para dispositivos, identificadores de recursos y operaciones, con despacho por lote. Medir antes de introducir abstracciones en cada dibujo. Mantener una sola API por sesión. Si falta una capacidad al inicio, indicar cuál y permitir relanzar con DX12. Ante fallo tras empezar a renderizar, cerrar de forma ordenada, sin mezclar dispositivos ni esconder trabajo perdido.

Las integraciones de terceros son una decisión pendiente. Probar primero soporte Vulkan nativo. Si fuera imprescindible compartir texturas y semáforos con DX12, verificar formato, tipo de handle, propiedad, sincronización y coste para cada recurso. La presencia de KHR_external_memory_win32 y KHR_external_semaphore_win32 no garantiza esa ruta. Si FSR Calidad, HDR o XeSS ×2 quedan sin equivalente, declarar el modo incompleto y conservar DX12 para jugar.

## Caché y verificación

Reservar un espacio independiente por API para SPIR-V, reemplazos, historial y caché del controlador. Ver [política de caché](shader-cache.md#hntr-vulkan). Usar programas de prueba propios y [replay](../gpu-replay.md) solo donde su cobertura esté demostrada. El replay actual de RCAS es limitado. Comparar casos enteros exactos y fijar tolerancias por operación de coma flotante antes de ver los resultados. Validar módulos con [SPIRV-Tools](https://github.com/KhronosGroup/SPIRV-Tools). Una validación correcta de SPIR-V no basta para probar píxeles.

La evaluación final sigue [rendimiento](performance.md), [regresión visual](../visual-regression.md) y [pruebas](testing.md). Mantener resolución de salida 2560×1440, FSR Calidad, RT, HDR y parámetros de escena idénticos en la prueba de paridad. Comparar además ambos motores sin generación de cuadros en una serie separada para distinguir cuadros base de los presentados.
