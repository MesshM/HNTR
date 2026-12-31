# Credits and Build Lineage

## HNTR 1.5.0

- `motor-vulkan/` es una copia de **WingVIn 0.1.22**, de maxwell_wingvin, el puerto a Windows de **PengVIn** (`d5df33ff`), GPL-3.0-or-later. Sus créditos, licencias y procedencias están en `motor-vulkan/README.md`, `THIRD-PARTY.md` y `docs/WINGVIN.md`. Cambios de HNTR: sin mods ni lanzador, y las órdenes `settings`, `shaders --json` e `import-saves`. Las reglas de `hntr_settings.rs` siguen a las de su lanzador (`gui/view.rs`).
- `motor-vulkan/crates/pengvin-runtime/src/route/hntr.rs` es de HNTR: lleva al motor Vulkan la prueba completa de DirectX 12, sobre el vuelo de cámara de PengVIn.
- El controlador gráfico de Vulkan es **Mesa 26.3.3** (RADV, licencia MIT) con `motor-vulkan/patches/windows/mesa.patch`, que lleva los cambios de PengVIn, WingVIn y KittenSX y la petición de Mesa 47299.
- `crates/larp-core/src/direct_wait.rs` adapta `crates/pengvin-linux/src/futex_windows.rs` de WingVIn.
- `card_threads_first` en `crates/larp-hle/src/modules/placement.rs` sigue a `crates/pengvin-linux/src/thread_windows.rs` de WingVIn.
- `crates/larp-hle/src/modules/dstorage/ahead.rs` adapta `crates/pengvin-hle/src/modules/dstorage/ahead.rs` de WingVIn. Guarda los datos en memoria propia, porque DirectStorage de PC no pasa por la caché de Windows.

## HNTR 1.3.0

- VIctory Bogdy 3.4.1 (GPL-3.0-or-later), Darner contributors listed in its `CREDITS.md` and `NOTICE.md`, including the native lineage Hustler by CoinTosser, larp by CNF and LarpCity. AMD DxcCache matching follows `native/crates/bogdy-pc/src/system/trim.rs`. First-shot mesh formats and derivation follow `apps/bogdy/src/pipeline_list.rs`.
- Traffic and pedestrian density in `apps/larp/src/native/population.rs` and `crates/larp-game/src/hooks.rs` comes from Vodka by skuza via Darner and VIctory Bogdy 3.4.1 contributors (`native/crates/bogdy-pc/src/engine/crowds.rs` and `native/crates/bogdy-game/src/hooks.rs`, GPL-3.0-or-later).
## Reflections, fog and smoke

- HNTR contributors, `crates/larp-gpu/src/denoiser.rs` and `denoiser.hlsl` (raw mirrors). Default configuration queries follow AMD FidelityFX Denoiser 1.2.1, Advanced Micro Devices, Inc., `ffx_denoiser.h`.
- `crates/larp-gpu/src/draw/fog.rs` and `fog_even.hlsl` adapt VIctory Bogdy 3.4.1, `native/crates/bogdy-pc/src/render/smooth/fog.rs` and `native/crates/bogdy-pc/shaders/fog_even.hlsl`. Direct3D 12 port by Darner contributors, filter and shader bindings by PengVIn contributors (`external/fog.comp`, 0.3.3, 868b0c8), as credited in Bogdy's `NOTICE.md` and `CREDITS.md`.

## Upstream foundation

This project is a branch from [larp-frontier](https://git.gtahub.st/cuddlyblanket/larp-frontier) from CuddlyBlanket on Forgejo (not on github, but it is GPL-3.0-or-later). It is specifically on the 0.6 branch and is trying to be compatible with the 0.6 launcher specifically from larp-frontier (`3355eda`). It includes the Xbox Series GDK loader, some host modules, a d3d12 translation layer and a shader compiler.

## Release chain from `larp-frontier` (`3355eda`) to `v0.6.3`

The larp-more-better repository is a set of larp-frontier changes recorded in a series of commits from the base 3355eda commit.

Every tagged release, the full engine source is committed at the root of the repository and the launcher source is at launcher/

The BUILD.txt file is a text file that is included in Windows archived files that details the engine commit and SHA256SUMS.txt is another text file that has checksums of binaries.

| Release | Engine / tag commit | Crates and paths | Recorded changes on top of `larp-frontier` (`3355eda`) |
|---|---|---|---|
| `v0.6.0` | `fe98c7b` | `crates/larp-gpu/`, `crates/larp-shader/`, `crates/larp-hle/`, `launcher/` | Parallel four-packfile `cache-v06` precompilation, 8 to 10 GB VRAM streaming cap with WDDM spill guard, planar and interior mirror constant-binding recovery (`#22`), free core placement on Intel hybrid CPUs (`f10205c`), DLAA mip-bias cap (`#46`, `ea948d4`), submerged-volume column-partition fix (`#90`, `moistman7`), native `5120x2160` ultrawide (`#124`, `33b5dfc`), and standalone Rust Desktop Launcher (`launcher/`) |
| `v0.6.1` | `5d9aea1` | `crates/larp-gpu/`, `crates/larp-ingame-ui/`, `packaging/frontier-launcher/` | Dedicated present-queue and 10-bit HDR10 Quick Side Panel and HUD rendering, wrapping menu navigation, `tree_tessellation_enabled` defaulting to `off` (`030a9dd`), and live presented FPS with active frame generator in the compact HUD (`04952d1`) |
| `v0.6.2` | `47542cc` (`a712fff`) | `crates/larp-shader/`, `crates/larp-ingame-ui/`, `packaging/frontier-launcher/` | Opt-in controller `Start+Select` chord (`a88b126`), live-lane gating and 32-bit tile-flag reads in the four tiled shadow classifiers (`490c1c5`), single-wave shared-memory merge barriers (`4d2ba45`), `LARP_TILED_SHADOWS=stripped` dispatch order (`cfdb762`), and `shader_replace = auto` (`406c3b8`) |
| `v0.6.3` | `5c6340c` (`e605cbd`) | `crates/larp-shader/src/emit/`, `crates/larp-gpu/src/perf_flags.rs`, `launcher/compat/v0.6/` | Zero bundled replacement shaders (`bin\shader-replace\` removed), native `CS_SortRayTiles` (`a1bf269d5b19f025`) and `b1317a69b11072be` radix-sort translation (`c4b86a9`, `64b80db`, verified with `zecadinha` and `skodar`), and conservative default-off `LARP_HEAP_PASS_CLAIM`, `LARP_DEEP_BARRIERS` and `LARP_COPY_BATCH_BARRIERS` across engine and launchers (`e605cbd`) |
| `v0.8.0` | `4f79012` / launcher `f2d40e6` | `crates/`, `apps/`, `launcher/` | Fat-LTO + PGO portable `x86-64-v3` and Zen 5 builds, 2 MB Large Pages (`MIMALLOC_ALLOW_LARGE_OS_PAGES=1` + Win32 LSA helper + UAC split-token detection), VBS/HVCI & Power Saver preflight warnings, NVIDIA Streamline FG (`skodar`), Beer RR raw reflections & varied weather (`Beer`), Vodka shader optimizations & `#4044`/`#4224`/`#4312` fixes (`Vodka`), DualSense USB/Bluetooth PS5 haptics (`dualsense-ps5-compatibility`, `DualSense PS5 Parity`, `SAxense`), NVIDIA foliage flicker (`alfredhermesthethird`), far-lamp `TextureCubeArray` (`#248`/`#129`), Vignette-OFF bilateral-grid fix, DLSS SR idle-release hitch fix, live DLSS mode switch (`#305`, `EmanuelErnesto`), 5K/ultrawide lighting tiles (`#284`, `plt-ops`), PS5 Pro preset (`Feroz`), water disturber order (`#217`, `@Phantom`), Intel XeSS 3.0.2 bundling, and unified `lmb.toml` settings/presets |
| `v0.8.1` | `ec5b73a` / launcher `dae869d` | `crates/`, `apps/`, `launcher/` | Beer RR ray capture after culling and restored water/glass guide layers (`Beer`), Beer RR on in the PS5 Pro and High End PC presets, `D16_S8` depth-bias scaling for headlight shadow ripples (`Beer`), `#4020` mip-streaming repair and complete-texture guard (`Vodka`), 12 GiB+ mip-pressure recovery, MVFG backend, RTX 40-series `3x`-`6x` MFG and RTX 20/30-series external MFG proxy rule, FG Camera Mode with non-16:9 Synced (GPU) fix, `Streamline (Skodar)` label (`skodar`), Sony-only DualSense haptics with Xbox rumble restored, personal `card_budget`, v0.6.3 frosted-glass HUD and 27 advanced F10 rows (RenoDX HDR sliders), and launcher self-contained Large Pages setup, bounded cache carry, DLC reconciliation, strict NVIDIA profile probe, one-click pagefile fix and PS5 Pro preset parity |

## Generador de fotogramas MVFG

`crates/larp-gpu/src/mvfg.hlsl` y `mvfg.rs` son una adaptación a D3D12 de `native/m3b3/mvfg.comp`, de **ps5-mvfg**, cuyo autor es **Sword** ([Swordpdf](https://github.com/Swordpdf/ps5-fgng), GPL-3.0-or-later). El proyecto se llama ahora ps5-fgng; el archivo original está en sus etiquetas `v0.1` a `v0.9`, donde también constan los cambios de sus colaboradores.

La adaptación a PC es de **Yve** (omnicrash), en gamingwithhomie/larp `8f9b63f9f` (PR 98), y la pasada `interface`, de **Iván** (`7bee226a3`). Lo dice el [`CREDITS.md` de Larp-Fusion](https://github.com/DropltLikeItsHot/Larp-Fusion/blob/main/CREDITS.md); el repositorio original está bloqueado en GitHub y no se ha podido comprobar en él. LarpMoreBetter no nombraba a ninguno.

Después pasó por larp-dilih, [bandaid](https://github.com/dsvk/bandaid) (8-12-2026), [larp-frontier](https://git.gtahub.st/cuddlyblanket/larp-frontier) (9-12-2026) y LarpMoreBetter, según sus historiales públicos.

Las reglas `hidden` y `nearer` de `LARP_MVFG_ON` siguen las de ps5-mvfg v0.9, de Sword y bsilva.

## Reproducing a release from source

Building from source is possible but it does require some specific things:
windows 10 or 11 64 bit
Visual studio 2022 build tools with c++ support
The windows sdk
rust 1.98.1. You can pin this version in rust-toolchain.toml file.

It seems that the bin/larp.exe binary is built for x86-64-v3 with the dist Cargo profile and the bin/larp-znver5.exe is built with znver5 and the release-znver5 profile.

This file is used to ensure parity between launcher/compat/v0.6/ and Desktop Launcher settings as well as pinning engine shas.

```powershell
# 1. Verify workspace tests
cargo test --workspace --locked

# 2. Build bin\larp.exe (x86-64-v3 Fat-LTO profile)
$env:RUSTFLAGS = "-C target-cpu=x86-64-v3"
cargo build --profile dist --locked --target x86_64-pc-windows-msvc -p larp

# 3. Build bin\larp-znver5.exe (AMD Zen 5 Fat-LTO profile)
$env:RUSTFLAGS = "-C target-cpu=znver5"
cargo build --profile release-znver5 --locked --target x86_64-pc-windows-msvc -p larp

# 4. Test and build larp-launcher.exe
Set-Location launcher
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
cargo test --locked --release
cargo build --locked --release --target x86_64-pc-windows-msvc -p larp-launcher
```

## Third-party notices

See [`LICENSE`](LICENSE) for the `GPL-3.0-or-later` license text and [`packaging/frontier-launcher/THIRD-PARTY.txt`](packaging/frontier-launcher/THIRD-PARTY.txt) for unmodified redistributable runtime libraries, statically linked open-source libraries (`libdeflate` 1.27 under `MIT`, `libopus` 1.5.2 under `BSD-3-Clause`) and `RenoDX` (`MIT`, Carlos Lopez / `clshortfuse` and contributors).

## Lanzador de HNTR

El diseño de `launcher-hntr` (estilos, iconos, fondo y tipografía Outfit, con licencia OFL en `launcher-hntr/src/fonts`) viene del lanzador de Vodka Continued, de skuza y colaboradores, con licencia GPL-3.0-or-later.

## AMD Anti-Lag 2

`crates/larp-gpu/src/antilag.rs` viene del mismo archivo de Vodka Continued, de skuza y colaboradores (GPL-3.0-or-later), que a su vez lo tomó de larpcity y de `eikkapine/jaxe`. Las llamadas y estructuras siguen la cabecera `ffx_antilag2_dx12.h` de AMD ([AntiLag2-SDK](https://github.com/GPUOpen-LibrariesAndSDKs/AntiLag2-SDK), licencia MIT, Copyright (c) 2024 Advanced Micro Devices, Inc.).

## AMD ADLX

`crates/larp-gpu/src/adlx.rs` lee la gráfica (uso, reloj, vatios, temperatura y si está de fábrica) con la biblioteca del controlador de AMD. Los nombres y las posiciones de los métodos están transcritos de las cabeceras del SDK oficial ([ADLX](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX) 2.0, licencia MIT, Copyright Advanced Micro Devices, Inc.). No se incluye ningún archivo binario suyo.

## Estabilidad (de Suspect 3.0.1)

Estas piezas vienen de [Suspect](https://github.com/DKSus17/Suspect) 3.0.1 (GPL-3.0-or-later), adaptadas al modo nativo. Suspect cita en su `NOTICE.md` a los autores de cada una, todas GPL-3.0-or-later:

| Pieza | Archivo | Autores |
|---|---|---|
| Espera a la memoria de cuadros y llamadas a objetos que ya no existen | `larp-loader/src/pool_wait.rs`, `script_null.rs` | trustno1-coder (Darner), sobre la guarda del paracaídas de VODKA |
| Dos fallos de guiones | `larp-loader/src/script_guard.rs` | VODKA (skuza), con LinkoArts, ka1qux (Clancy) y sanleesam |
| Tipo que no se encuentra | `larp-loader/src/kind_lookup.rs` | tomk134 (Polka) y ka1qux (Clancy) |
| Fin del proceso tras un cierre | `larp-loader/src/crash_exit.rs` | ParkerMcI (DropItLikeItsHot) |
| Volcado pequeño | `larp-loader/src/minidump.rs` | Suspect |
| Lista de objetos visibles | `guards/instance_list.rs` | grosterr y sanleesam (VODKA), por Darner |
| Eventos, vehículos, interiores, partes y menús | `guards/event_pool.rs`, `vehicle_lod_distances.rs`, `interior_bounds.rs`, `entity_components.rs`, `page_transitions.rs` | PengVIn, que nombra a mythical-larp y VIne-xmem |
| «Ningún modelo» y cristal bajo el agua | `guards/model_check.rs`, `water_glass.rs` | Kelvaroq (Kelvaroq-Resurrectum 0.4.0), el cristal según Coroq |
| Velocidad que oyen los guiones | `guards/script_rate.rs` | Coroq |
| Cuadros oscuros al sol | `larp-shader/src/emit/by_hash/code.rs` | frizzynero (Whiskey) y clemthohere (NEAT) |
| Descriptores que se vuelven a intentar | `larp-gpu/src/descriptor.rs`, `draw.rs` | gamingwithhomie (LarpCity), con vanya890 y saurabhbhoir456 |
| Bloques de memoria que se vuelven a pedir | `larp-gpu/src/heaps.rs` | Suspect, con el plazo de Coroq |
| Reconstrucción de estructuras de rayos | `larp-gpu/src/rt.rs` | ExzoTikStyle y vanya890 (LarpCity), por 808squigg (Fidelity) |
| Memoria por debajo de 4 GB e identificadores de hilo | `larp-hle/src/modules/xmem.rs`, `placement.rs` | OreoFR (Mandy), con skuzadev y twinsticks (VODKA) y recompdev (tequila) |
| Una vista para cada parte de la luz | `apps/larp/src/native/subrender.rs` | uttogg (VODKA), también en recompdev/tequila |
| Espera al guardar una partida | `larp-hle/src/modules/xgamesave.rs` | Suspect |

`guards/` es `apps/larp/src/native/guards/`; el resto está en `crates/`.

## Imagen

- **Distancia de árboles** (`apps/larp/src/run/tree_quality.rs`): la causa de los árboles que desaparecen y la idea de las pruebas del gancho entero vienen de Coroq (GPL-3.0-or-later), archivo `apps/coroq-engine/src/hooks/tree_detail.rs`.

## Shaders

Los tres retoques son ideas del proyecto EngineHook 3.3.0 (GPL-3.0-or-later), paquete `crates/enginehook-shader-tuning`. Sus archivos no tienen fila en `docs/provenance.tsv`: son propios de EngineHook. Aquí están escritos de nuevo.

- **Luz indirecta sin leer dos veces el mismo punto** (`crates/larp-shader/src/emit/by_hash/one_texel.rs`): de `src/one_texel.rs`.
- **Luces: cálculos donde se usan** (`crates/larp-shader/src/emit/by_hash/late_lines.rs`): de `src/late_lines.rs`, con su lista de programas. El pase que mueve los cálculos ya estaba en el traductor.
- **Luz indirecta en el tiempo: lecturas juntas** (`crates/larp-shader/src/emit/by_hash/early_reads.rs`): de `src/early_reads.rs`, con sus tres grupos de lecturas (`temporal`) y la pregunta que siempre responde lo mismo.

## Preparación

- **Geometría descomprimida antes de jugar** (`tools/larp-baker/src/rpf_bake.rs`, `crates/larp-gpu/src/rpf_packs.rs`): la idea de guardar las piezas zlib de los `.rpf` en LZ4 y servirlas por DirectStorage viene de EngineHook 3.3.0 (GPL-3.0-or-later), `crates/enginehook-adapter/src/dstorage/piece_store`. Conversor, formato y códec LZ4 son propios.

## Procesador y pases del juego

De EngineHook 3.3.0, Copyright (C) 2026 el proyecto EngineHook (GPL-3.0-or-later). Estos archivos no tienen fila en su `docs/provenance.tsv`: los escribió EngineHook.

- **Escritura rápida de las listas de lotes** (`apps/larp/src/native/batch_fill.rs`): sitio, bucle nuevo y pruebas de `crates/enginehook-adapter/src/batch_list_fill` y `sites/batch-list-fill.toml`.
- **Envío temprano de listas** (`apps/larp/src/native/early_submit.rs`): sitio, orden de las llamadas y pruebas de `crates/enginehook-adapter/src/early_submit` y `sites/early-submit.toml`. El modo `idle` es de HNTR.
- **Pase de efectos vacío** (`apps/larp/src/native/empty_effects.rs`): sitios, contadores e idea de `crates/enginehook-adapter/src/wide_clear` y `sites/wide-clear.toml`. HNTR mantiene el borrado, que EngineHook también salta.
- **Recolector de objetos para los rayos** (`crates/larp-rt-gather`, `apps/larp/src/native/rt_gather.rs` y `rt_gather/`): paquete `crates/enginehook-rt-gather` completo, con sus pruebas, y el enganche de `crates/enginehook-adapter/src/rt_gather` y `sites/rt-gather.toml`.

## Arreglos de guiones

- **Arreglos de misiones** (`apps/larp/src/native/script_fixes`, `LARP_SCRIPT_FIXES`): de EngineHook 3.3.0 (GPL-3.0-or-later), proyecto EngineHook, `crates/enginehook-adapter/src/script_fixes` (`mod.rs`, `rows.rs`, `time.rs`, `clock.rs`, `tests.rs`, `tests_time.rs`) y `crates/enginehook-adapter/sites/script-fix-rows.toml`, `script-time-rows.toml`, `script-fixes.toml` y `script-time.toml`. Su `NOTICE` y `docs/provenance.tsv` no citan otro origen para estos archivos. Solo van las correcciones que EngineHook trae encendidas, menos las tres que comparan por igualdad un tiempo que seguiría los FPS (su regla `mark`); la instalación, las variables y las tablas en Rust son de HNTR.

## Prueba de rendimiento

- **Arranque directo** (`apps/larp/src/bench_route/direct.rs` e `intro.rs`): los sitios, sus bytes, los guiones que no arrancan y cómo se termina la introducción vienen de `crates/asi/src/title/direct.rs`, `title.rs`, `boot.rs` y `startup.rs` de [VIrage](https://github.com/VIrage-bench/VIrage) 1.0.0, del equipo VIrage-bench y sus colaboradores (GPL-3.0-or-later).

- **Multitudes, tráfico y explosiones** (`apps/larp/src/bench_route.rs`): las direcciones de las funciones del juego vienen de `crates/pengvin-runtime/src/native_catalog.rs` de PengVIn (GPL-3.0-or-later), y sus parámetros, de `vise_game.hpp` de [VISE](https://github.com/letilav0/VISE), de letilav0 (licencia MIT, Copyright (c) 2026 letilav0).
- **Ruta** (`apps/larp/src/bench_route/hntr_completo_v1.route`): los caminos de costa, campo, centro, interior y final derivan de los de [VIrage](https://github.com/VIrage-bench/VIrage) 1.0.0 (GPL-3.0-or-later).

## Lanzador de HNTR

- Restablecimiento, copias diarias y avisos de antivirus en `launcher-hntr/src-tauri/src/main.rs` y `launcher/apps/larp-launcher/src/saves.rs`. Ideas de VIctory Bogdy 3.4.1 (GPL-3.0-or-later), colaboradores de Bogdy y Darner citados en `CREDITS.md` y `NOTICE.md`, sobre Hustler de CoinTosser y larp de CNF y LarpCity. Referencias en `native/crates/bogdy-pc/src/panels/f1/tools.rs`, `docs/setup-and-quickstart.md` y `docs/troubleshooting-and-crashes.md`. Implementación propia.
