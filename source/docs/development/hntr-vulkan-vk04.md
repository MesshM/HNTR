# VK-04 · Cobertura comprobada y carencias

[Plan](hntr-vulkan-tareas.md) · [VK-02](hntr-vulkan-vk02.md) · [Caché](shader-cache.md#hntr-vulkan)

Una RX 9060 XT, controlador AMD 26.12.1, Windows 11. El juego no se ha ejecutado en Vulkan. Una comprobación aislada no acredita una imagen correcta en partida.

## Programas del juego

`vodka prepare-vulkan` leyó los 25 986 contenedores en dos minutos y medio GB de RAM. Los archivos del juego solo se leen.

| Etapa | Programas |
| --- | --- |
| Vértice | 2 193 |
| Píxel | 12 069, de ellos 1 123 en wave32 |
| Cómputo | 2 689, de ellos 1 531 en wave32 |
| Malla | 8 765 |

- **Válidos** — Los 25 716 programas traducidos pasan `spirv-val`, todos comprobados.
- **Sin equivalencia** — 435 programas. 232 son mitades de un programa de geometría fusionado (195 de la etapa de geometría y 37 de vértice) y otros 158 terminan saltando a su pareja. Hay que traducirlos juntos, y falta conectarlo. Los 45 restantes leen datos de su propio código de una forma que el traductor no puede demostrar segura. Se rechazan con su motivo, sin entregar un módulo inválido.
- 30 contenedores no llevan programa nativo.
- **Controlador** — En muestras al azar no rechazó ninguno. De 450 de cómputo, 337 se compilaron y 113 no terminaron en 25 s. De 700 gráficos, compilados por etapas, 696 terminaron y 4 no.
- Los programas gráficos se han traducido por separado. En el juego dependen también de los formatos y etapas de su pipeline, con otras opciones y otras claves.

### Tiempo y memoria del compilador de AMD

**Problema abierto.** Los programas grandes de cómputo ocupan varios MB de SPIR-V. En aislamiento, los treinta mayores no terminan en 30 s y usan alrededor de 1,5 GB cada uno. Al crear todos seguidos, el proceso pasó de golpe a 40 GB y se detuvo. No se ha identificado qué programa lo provoca. No lanzar `prepare-vulkan --pipelines` sobre el juego completo sin un límite de memoria.

Medido con muestras de programas aislados:

- El directorio no es la causa principal. Sin él se atascan los mismos.
- Tratar los registros como valores (`compute_ssa`) bajó la mediana de 3,9 a 0,9 s en 64 programas.
- Buscar una vez por grupo de palabras, y no por palabra, bajó los atascos de más de 9 s de 41 a 24 de cada 110. Las muestras no son los mismos programas, así que es orientativo. También corrige accesos que cruzan dos páginas.
- Compilar sin optimizaciones apenas cambia el tiempo. Se descartó.

Siguiente paso: reducir el código de los accesos con formato y de los descriptores, y comparar con lo que tarda DX12 con el mismo programa.

## Reemplazos

HNTR tiene 111 fuentes HLSL de reemplazo. Los compilados son DXIL y no sirven en Vulkan.
Con sus registros desplazados, 103 compilan a SPIR-V válido con DXC. En 6 el compilador falla por un error propio y 2 usan `FrontFacing` de una forma que Vulkan no admite. Aunque compilen, falta adaptar sus enlaces de recursos al contrato del traductor. Sin eso, esos programas usarían el original del juego.

## Dibujo

Resultado calculado con las reglas, píxel a píxel: profundidad, stencil, mezcla, cobertura con 4 muestras en las posiciones estándar, mipmaps con filtrado, recuento de muestras y un dibujo indirecto. Todas las imágenes usan la disposición `GENERAL`, correcta y fácil de seguir, con un coste sin medir. Faltan capas, cubos, 3D, comparación de sombras, anisotropía, sesgos y estados menos comunes.

## Rayos

400 triángulos en 4 instancias, una reflejada y otra invisible, con 4 096 rayos y máscaras. Construida, compactada (de 51 812 a 37 172 bytes) y actualizada en el sitio, da los mismos impactos que un cálculo en CPU. Se excluyen 6 rayos que caen en una arista. Los programas del juego recorren las estructuras de la consola por sí mismos. Falta comprobarlos con estructuras reales, reflejos y sombras.

## Colas

Una sola cola. FSR no necesita más, según [VK-02](hntr-vulkan-vk02.md#integraciones). La espera entre colas se estudiará en VK-06 si aporta algo medible.

## Lo que depende de jugar

Referencia de DX12 con cámara fija (VK-00), revisión visual, rendimiento, HDR en pantalla, entrada y F9/F10.
