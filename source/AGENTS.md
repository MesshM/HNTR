# AGENTS.md: reglas para quien cambie HNTR

Valen para personas y agentes. Las rutas son relativas a `source/`.

## Prioridad y objetivo

- Solo AMD y solo Windows 11. No se añade nada para NVIDIA ni Linux.
- **DirectX 12 es el motor de HNTR** y el de fábrica. Vulkan es un segundo motor aparte, `motor-vulkan/` ([qué es](docs/hntr-vulkan.md)), por decisión del dueño del repositorio (31-12-2026). Vive en `<destino>\vulkan` y no comparte archivos con el primero. En su código se cambia lo mínimo, para poder traer versiones nuevas de WingVIn.
- El equipo que manda, y el único probado:

| Pieza | Datos |
|---|---|
| Gráfica | Radeon RX 9060 XT, 16 GB, RDNA 4 (32 unidades de cálculo, bus de 128 bits) |
| Procesador | Ryzen 7 5700X, Zen 3, 8 núcleos y 16 hilos, 32 MB de caché L3 |
| Sistema | Windows 11 de 64 bits, 64 GB de RAM |
| Pantalla | 2560×1440 con HDR |

- Objetivo: **35 FPS reales estables** (sin contar los cuadros generados). El path tracing se probó y está apartado: no existe en HNTR ([por qué](docs/hntr-path-tracing.md)); si se retoma, el mínimo con él sería 31.

## Reglas que no se rompen

- **Matemáticas RDNA2 sin fusionar:** `v_mac` y `v_mad` se traducen como `Mul` y `Add` separados (`crates/larp-shader/src/emit/lower.rs`). Nunca se emiten como `FMad` de DXIL. Solo `v_fmac` es fusionada. Juntarlas produce manchas negras.
- **Caché de shaders:** un cambio en `crates/larp-shader/`, `crates/larp-shader-abi/`, `shaders/` o `crates/larp-gpu/src/shader_cache.rs` puede obligar a todos a volver a preparar. Dilo en el commit. Cada archivo nuevo del traductor tiene que estar en una sola de las listas que genera `crates/larp-shader-abi/build.rs` (`larp_shader::sources()` y las demás); lo comprueba `crates/larp-shader/tests/sources.rs`. Si falta, se podrían reutilizar traducciones viejas.
- **Caché de pipelines:** sigue separada por gráfica y controlador (`crates/larp-gpu/src/pipeline/blobs.rs`). La prueba `legacy_windows_blobs_are_ignored_and_incomplete_identity_reuses_only_memory` tiene que pasar.
- **Nada ajeno en el repositorio:** ni `.exe`, `.dll`, `.pdb` o `.zip`, ni archivos o volcados de juegos, ni SDK propietarios, claves o títulos con marca de juegos.
- **`locales/*.json`** tiene que ser JSON válido en UTF-8. No hay integración continua que lo compruebe: hazlo tú.
- **Dos registros de ajustes:** el del motor (`crates/larp-settings-core`) y el del lanzador (`launcher/crates/larp-settings-core`). Un ajuste nuevo va en los dos, con su texto y su sección en `launcher-hntr/src-tauri/src` (`textos.rs` y `secciones.rs`); lo comprueban las pruebas del lanzador.

## Cambios

- Una mejora, un interruptor y un commit. Sin arreglos sueltos ni cambios de formato mezclados.
- Nace **apagada** y se enciende solo después de medirla y probarla en el juego. La excepción son las guardas que solo actúan donde el juego se cerraría ([estabilidad](docs/hntr-estabilidad.md)).
- Si el código viene de otro proyecto GPL, cita proyecto, autores y archivo en [`CREDITS.md`](CREDITS.md).
- Commits en español.
- Un arreglo de código lleva su prueba.
- Di siempre qué se ha probado en el juego y qué solo con pruebas automáticas.
- No se sube nada a GitHub ni se publica una versión sin que lo pida el dueño del repositorio.

## Agentes: quién compila y quién mide

Decisión del dueño del repositorio, 30-12-2026. **Ninguna sesión crea compilaciones de prueba.**

- **Solo el orquestador compila**, y solo la versión que se va a instalar: une las ramas, compila una vez con `scripts/compilar-hntr.ps1` y la instala en `C:\Games\HNTR`. Si no te han dicho que eres el orquestador, no lo eres.
- **Las demás sesiones entregan código:** commits en su rama y su copia de trabajo. No ejecutan `cargo build`, `cargo test`, `cargo run`, `pnpm build` ni `compilar-hntr.ps1`, no hacen ejecutables ni versiones aparte y no instalan nada.
- Pueden usar `cargo check` del paquete que tocan, porque no crea ningún programa: con `CARGO_TARGET_DIR` en `C:\Games\HNTR\build\check-<rama>`, nunca mientras exista `C:\Users\Public\inv\v5\MIDIENDO`, y borrando esa carpeta al entregar.
- Un arreglo sigue llevando su prueba automática escrita. La sesión dice que no la ha ejecutado.
- **La única prueba de rendimiento es la del lanzador** («Rendimiento → Empezar prueba»), sobre la versión instalada, y la pasa el orquestador. Mide el motor elegido en Ajustes, DirectX 12 o Vulkan. Ni VIrage ni guiones propios, salvo que el dueño lo pida.
- Una versión instrumentada para grabar el perfil (PGO) solo la hace el orquestador, y una sola vez por versión.

## Agentes: contexto y relevo

- **Manda la ventana de contexto**, no el uso diario o semanal del plan. Ese uso se mira solo de pasada y no decide cuánto trabajo se hace ni cuándo se para.
- Al **70 %** de contexto, cada chat escribe su relevo en un archivo: qué está hecho, qué falta, dónde está cada cosa, decisiones tomadas y siguiente paso.
- Antes de llegar al **80 %** se abre, sin preguntar, un chat nuevo que lo sustituye y que empieza leyendo ese archivo. Vale también para el orquestador, que además vigila a los chats que ha abierto y los releva igual.
- El chat relevado no sigue trabajando: dos chats nunca tocan los mismos archivos.
- El relevo usa **el mismo modelo y el mismo nivel de pensamiento** que el chat al que sustituye.
- En Codex y Antigravity sí se vigila el uso de su plan: antes de cada encargo se mira cuánto queda y no se agota.
- Si la aplicación no deja abrir el chat en ese momento, se deja el relevo escrito, se le dice al usuario y se sigue con pasos pequeños.

## Compilar e instalar

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR
```

- En una instalación nueva hay que añadir `-Juego` con la carpeta del juego.
- El destino nunca está en AppData. Todo lo de HNTR vive en él.
- No compartas la carpeta de compilación entre copias del repositorio (árboles de trabajo) sin renovar la fecha de sus archivos al cambiar de copia: cargo identifica los paquetes por su ruta relativa y reutilizaría lo compilado de la otra.
- Los intermedios van a `<destino>\build\instalar` y se borran al terminar. `-Conservar` los deja. Cualquier otra compilación (pruebas incluidas) va también dentro de `<destino>\build`, con `CARGO_TARGET_DIR`, y se borra al acabar.
- Cierra HNTR y el juego antes. Si la instalación falla, el guion repone la versión anterior.
- Los componentes que no están en el repositorio se listan en el [README](../README.md#componentes-que-no-están-en-el-repositorio).

## Pruebas automáticas

Solo las ejecuta quien el dueño del repositorio diga; ver [quién compila y quién mide](#agentes-quién-compila-y-quién-mide).

```powershell
cargo check --locked --workspace --all-targets
```

- Motor: `larp`, `larp-hle`, `larp-settings-core`, `larp-ingame-ui`, `larp-shader` y `larp-gpu` (esta con `--features larp-formats/bcpack`).
- Lanzador: en `launcher/`, `cargo test --locked -p larp-launcher -- --test-threads=1`, con HNTR, el juego y cualquier otro programa `larp*` cerrados.
- Ventana del lanzador: en `launcher-hntr`, `pnpm build`, y después en `launcher-hntr/src-tauri`, `cargo test --locked`.
- **Compara siempre con `main`.** Ya hay pruebas que fallan o son inestables: lo que cuenta es la diferencia en la lista de `FAILED`. Compila `main` en una carpeta aparte y pasa los mismos filtros.
- **Ejecuta `larp-gpu` por módulos** (`-- list::`, `-- framegen::`, …). La tanda completa se cae y no sirve para contar.
- **D3D12 620 frente a 621:** el ejecutable de pruebas pide la versión 621 y la `D3D12Core.dll` instalada es la 1.620. Así unas 444 pruebas no consiguen dispositivo. Copia `<destino>\D3D12\D3D12Core.dll` a `<carpeta de compilación>\debug\deps\D3D12\` y cambia a 620 el número exportado `D3D12SDKVersion` en una copia del ejecutable de pruebas.
- Las pruebas en la gráfica de FSR y Ray Regeneration están en [su documento](docs/hntr-fsr-y-ray-regeneration.md#pruebas-en-la-tarjeta).

## Medir rendimiento

**Hoy se mide solo con la prueba del lanzador** ([regla](#agentes-quién-compila-y-quién-mide)). Lo que sigue es para cuando el usuario pida VIrage.

**Cuándo:** solo cuando lo pida el usuario. Hace falta antes de encender algo por defecto o de publicar una cifra.

**Con qué:** [VIrage 1.0.0](https://github.com/VIrage-bench/VIrage/releases/tag/v1.0.0), que no está en el repositorio. Empieza una partida nueva y mueve la cámara por recorridos fijos.

**Cómo:** con [`scripts/medir-virage.ps1`](scripts/medir-virage.ps1) (PowerShell 7). Necesita HNTR instalado con la caché preparada, y que el usuario sea administrador o del grupo «Usuarios del registro de rendimiento» para contar los FPS mostrados.

Preparación, una vez: copia [`scripts/hntr-corta.toml`](scripts/hntr-corta.toml) a una carpeta de fuera del repositorio y, a su lado, en `zones`, las tres zonas que nombra (de `tracks\zones` de VIrage). Para el recorrido completo por escenas, crea los archivos con [`scripts/crear-recorridos.ps1`](scripts/crear-recorridos.ps1) ([qué cubre](docs/hntr-plan-1.3.0.md#el-recorrido-principal-hntr-escenas)). Después, desde `source` y con HNTR cerrado:

```powershell
$corta = 'D:\bench\hntr-corta.toml'
./scripts/medir-virage.ps1 -HntrDir C:\Games\HNTR -Virage D:\virage\virage.exe -OutDir D:\bench -Pasadas @('base-1|virage-reference|', "base-2|$corta|", "al-1|$corta|anti_lag_2=true")
```

Reglas:

- Cada pasada es `nombre|recorrido|clave=valor;clave=valor`. Las claves sueltas son de `[graphics]` de `lmb.toml`; con prefijo, `ui.`, `diag.` y `raw.` van a su sección, y `env.LARP_X=1` pone esa variable solo en esa pasada. Sin claves: Anti-Lag 2 y Ray Regeneration apagados, FSR Calidad y ×2.
- El guion espera a que HNTR esté cerrado. **Mover el ratón o tocar el teclado no anula una pasada:** solo se anota. `-IdleMinutes` pide además un rato sin tocar nada. No le quites el foco al juego mientras mide; sin compilaciones, otros juegos ni programas pesados.
- Ajustes y partidas aparte: usa una copia de `lmb.toml` y su propia carpeta de datos; no modifica los del usuario.
- Borra las variables `LARP_*` heredadas: las que quieras comparar, con `env.`. Comprueba en `larp-startup.log` que quedaron puestas.
- Por escena da además p99,9, % de cuadros por encima de 28,57 ms, los diez peores con su posición, y el uso de gráfica y procesador en el 10 % de segundos más lentos: con la gráfica por debajo del 93 %, frena el procesador.
- Tres pasadas de la base y al menos dos de cada opción, alternadas.

**Qué números valen:**

- FPS medios y 1 % más lento **reales**: VIrage cuenta los cuadros del motor, sin los generados. Los FPS con generación se anotan aparte y nunca cuentan para el objetivo.
- Una pasada sola no demuestra diferencias de 1 o 2 FPS.
- El guion da por no válida una pasada incompleta, con carga ajena, sin foco o con opciones distintas de las pedidas, y la repite una vez. No uses las no válidas.
- Moviendo solo la cámara no se mide conducir, menús ni combate.

**Cómo anotar:** fecha, commit, controlador, ajustes, variables, recorrido, número de pasadas, y media y 1 % más lento por zona. Marca lo provisional. Las tablas publicadas están en [mediciones](docs/hntr-mediciones.md), con un resumen en el [README](../README.md#rendimiento); las carpetas de las pasadas no se suben.
