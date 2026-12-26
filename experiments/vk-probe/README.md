# HNTR VK-01 · prueba de cómputo aislada

Ejecutar desde esta carpeta con PowerShell 7 en Windows x64.

```powershell
pwsh -NoProfile -File ./run.ps1
```

El script compila kernel.hlsl con el DXC de Windows para DXIL y con el DXC del SDK de Vulkan para SPIR-V. El módulo apunta al entorno Vulkan 1.2 para usar LocalSize fijo y se valida para 1.3. El programa solicita Vulkan 1.3 y D3D12 FL12_0. Usa el primer adaptador DXGI AMD RX 9060 XT y exige coincidencia por LUID. Si falta un requisito, la prueba falla sin recurrir a otro adaptador.

## Requisitos del desarrollador

- Rust 1.98.1 MSVC, Visual Studio C++ y Windows SDK 10.0.26100.0. Cambiar la ruta de DXC con -WindowsDxc si hace falta.
- Cargador Vulkan de Windows y controlador del fabricante. SDK LunarG x64 1.4.370.0, directorio Bin con dxc, dxcompiler, spirv-val y el manifiesto y DLL de VK_LAYER_KHRONOS_validation. Indicar otro directorio con -ToolDir. El script apunta a ../tools/Bin y solo configura la capa para el proceso de prueba.
- Cargo.lock fija las dependencias. En otra máquina con el registro vacío, ejecutar cargo fetch --locked antes del script. La prueba local funciona sin red. Ejecutar el script antes de usar Cargo directamente porque los dos shaders binarios se incrustan al compilar.

## Qué se verifica

Dos pasadas con datos diferentes, recreando buffers y recursos de comandos. Cada una despacha 1, 63, 64, 65 y 4097 enteros en grupos de 64 hilos. Se compara la copia sin modificar en Vulkan y la transformación completa entre la CPU, DX12 y Vulkan. Cada caso conserva una palabra de guarda al principio y 64 al final. Las esperas de GPU tienen un límite de diez segundos. Solo se usa una cola por API y memoria de intercambio coherente en Vulkan.

Resultado en la RX 9060 XT con dispositivo Vulkan 1.4.367, familia 0, cola 0. Las tres pruebas unitarias y los diez casos en GPU pasaron. Coincidieron 8580 valores transformados por API. La ejecución final con VK_LAYER_VALIDATE_SYNC=1 registró cero errores y cero advertencias de validación Vulkan. El registro local se encuentra en Checks/vk-01.log bajo HNTR.

Este programa no carga el juego. Quedan fuera la traducción GFX10, la presentación, el trazado de rayos, el rendimiento y la equivalencia visual. No se modifica la selección de API de HNTR.

## VK-02

Ejecutar antes run.ps1 (VK-01) y ../translator-study/run.ps1, que traduce los programas GFX10. Este último necesita PengVIn-main junto a HNTR y Git.

```powershell
pwsh -NoProfile -File ./run-vk02.ps1 -Test all
```

| Prueba | Contenido |
| --- | --- |
| memory | Direcciones del juego resueltas en CPU y en GPU, alias, escrituras parciales concurrentes, reutilización con trabajo en cola |
| spirv | Programas GFX10 traducidos, con memoria contigua y con páginas dispersas |
| present | Ventana, triángulo, cambios de tamaño, minimizar, sin bordes y HDR10. Abre una ventana unos segundos. Imágenes en target/present |
| fsr | Escalado y generación de cuadros con las DLL Vulkan de AMD, frente a la imagen exacta. Necesita ../tools/fsr-vk. Imágenes en target/fsr |
| bench | Tiempos de memoria local visible frente a staging, compilación optimizada y sin validación |

present requiere una superficie que ofrezca HDR10. Resultados y límites en [decisiones de VK-02](../../source/docs/development/hntr-vulkan-vk02.md).

[Plan de Vulkan](../../source/docs/development/hntr-vulkan-tareas.md)
