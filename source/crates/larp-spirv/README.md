# larp-spirv

Traduce los programas GFX10 del juego a SPIR-V. Solo se compila con la característica `vulkan` del programa.

Procede de `crates/pengvin-shader` 0.3.2 de PengVIn, GPL-3.0-or-later, la misma licencia que este proyecto. Los créditos son de sus autores. Se han quitado los ejemplos.

Cambio de HNTR: la memoria del juego se busca en un directorio de páginas de 64 KiB en vez de en un bloque contiguo. Las páginas sin copia dan ceros, descartan escrituras y anotan el fallo. Las lecturas de varias palabras hacen dos búsquedas y pueden cruzar de una copia a otra. Está en `src/spirv/addresses.rs`, con cambios menores en `lower.rs`, `mem.rs`, `salu.rs`, `valu.rs` y `src/ir/builder.rs`, y se conserva como parche en `experiments/translator-study/directory.patch`.

Al actualizar desde PengVIn, volver a aplicar ese parche y ejecutar las pruebas de `experiments/vk-probe` y `vodka vulkan-check`.
