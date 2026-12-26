# Shader preparation and cache reuse

## HNTR Vulkan

La opción Vulkan del juego guarda sus shaders y pipelines en `<caché>/vkd3d` ([detalle](hntr-vulkan-vkd3d.md)). No cambia las claves de DX12. El `Cargo.toml` raíz y las versiones del `Cargo.lock` que usa el traductor forman parte de esa clave: declarar los módulos nuevos por ruta y añadir dependencias con conexión, porque `cargo --offline` puede bajar versiones de otras. Comprobar siempre `vodka shader-key` antes de instalar. Lo que sigue describe el motor propio.

Implementado para los shaders y los pipelines de cómputo en `crates/larp-vulkan` (`shaders.rs`, `pipelines.rs`), detrás de la característica `vulkan`. El ejecutable normal no lo contiene. Archivos comprimidos por contenido en `vulkan/spirv` y un archivo por tarjeta y controlador en `vulkan/pipelines`. La clave incluye las fuentes del traductor y todas las opciones. Faltan los pipelines gráficos y el historial. Consultar [estudio](hntr-vulkan.md) y [tareas](hntr-vulkan-tareas.md).

- Conservar las rutas DX12 existentes. Reservar un espacio separado para Vulkan por versión de formato. Mantener al margen los datos de usuario. Nunca importar blobs de D3D12, DXIL ni cachés RADV como pipelines Vulkan.
- Para SPIR-V incluir huella del programa, emisor y sus reglas, entorno objetivo, etapa, ABI de recursos, subgrupo, variantes y reemplazos efectivos. Exigir equivalencia entre preparación y juego.
- Para pipelines incluir SPIR-V, especialización, formatos, estado gráfico, layout y características activas. Comprobar versión, proveedor, dispositivo y pipelineCacheUUID de la [cabecera Vulkan](https://docs.vulkan.org/refpages/latest/refpages/source/VkPipelineCacheHeaderVersionOne.html). Particionar también por controlador y esquema de HNTR. Rechazar datos incompatibles y reconstruir solo la capa afectada.
- Separar manifiesto de inicio e historial por API, ejecutable, adaptador y configuración relevante. Solo migrar indicios de uso lógico después de verificar que las identidades representan el mismo trabajo.
- Comparar dos inicios en una carpeta de pruebas. Medir traducciones, aciertos de manifiesto y uso efectivo del controlador por separado. Comprobar integridad, escritura atómica, fallos de lectura, recuperación y vuelta a DX12.

## DX12

Treat three caches separately.

| Layer | What can change it | Evidence |
| --- | --- | --- |
| CPU translation | [Translation key](../../crates/larp-gpu/src/shader_cache.rs), hashed source including shader_cache.rs itself, settings and program rules | Prepared shader hits and misses, program keys and DXIL digests |
| Driver pipeline blobs | [Pipeline description and compiled code](../../crates/larp-gpu/src/pipeline/blobs.rs), adapter and driver compatibility | Successful loads, cache refusals and fresh creations |
| Startup manifest | [Manifest identity](../../crates/larp-gpu/src/pipeline/manifest.rs), including executable hash, settings, replacements and adapter bucket | Manifest load, skipped entries and startup timings on a repeat start |

A binary rebuild can change the manifest while preserving driver blobs. Never promise zero recompilation from the list of touched directories. Keep compatible data. Do not clear the player's cache to simulate a cold start.

## Changing one shader

A bug in one shader is fixed in that shader. The cost for players is small, so it is no reason to postpone the fix.

- A file in `shaders/replace/` changes only the program it names. Everything else stays as it was.
- A change in `crates/larp-shader` needs the translation table regenerated with `shader-manifest` before a release. With a current table, players rebuild only the programs whose output changed.
- Report how many programs change for each vendor. A change that alters most of them means a long preparation for every player and needs the maintainer's approval first.

## Before requesting a human playtest

Use the deployed package and the same adapter, working directory, shader replacements, configuration and cache path as the launcher's [child process](../../launcher/src-tauri/src/process.rs). Use the normal launcher save and cache for local handoff. Check disk space and ensure the player is idle.

```powershell
.\vodka.exe prepare-shaders "<game folder>" --prepare-mode full
```

The CLI defaults to translation only. Full requests driver pipelines for eligible shaders. Balanced uses compute and previously drawn graphics shaders. Capture both output streams. Check exit code, shader and pipeline counts, skips and any reported failures. A successful command with zero containers or zero pipelines cannot prove preparation.

Use the command map in AGENTS.md. Pass the ZIP to stage-playtest.ps1 and a private report path to -JsonOut. One local start must show frame progress, stable startup drain, 0 being made, pending_writes=0, clean exit and no remaining preparation load.

## Release evidence

Pass the package directory, expected -Profile and evidence JSON to release-check.ps1. Follow [release collection](../visual-regression.md) for the tracked collector and resume commands. Bind Full preparation, a prime and a distinct warm restart to the exact executables, shader replacements, settings, adapter and cache. Require zero shader misses and refused replacements. Eager mode needs a current manifest hit and positive manifest_skipped. Lazy mode needs a positive count of accepted disk loads. Combined queued and disk counts cannot prove reuse.

Verify a real embedded output-key hit and a forced source fallback in both Full and Play. Confirm signature, settings, source and host eligibility including on 8 GB devices. Table presence alone cannot establish reuse. Keep evidence private.
