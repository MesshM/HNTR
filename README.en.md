<p align="center"><img src="source/launcher-hntr/src-tauri/icons/icon.png" alt="HNTR" width="128" height="128"></p>

<h1 align="center">HNTR</h1>

<p align="center"><b>An engine and a launcher built only for Radeon.</b><br>
Windows 11 · DirectX 12 · FSR · Ray tracing</p>

<p align="center">
<a href="https://github.com/MesshM/HNTR/releases/latest"><b>⬇ Download</b></a> ·
<a href="#getting-started">Getting started</a> ·
<a href="#testers-wanted">I want to test it</a> ·
<a href="README.md"><b>Español</b></a>
</p>

![HNTR launcher, home screen](source/docs/imagenes/lanzador.jpg)

HNTR runs, on Windows 11, an Xbox Series (GDK) title you already own a copy of. No generic profiles: it is designed, tuned and measured on an RDNA 4 Radeon.

**Between 38 and 49 real FPS on average depending on the scene, at 1440p with HDR**, on an RX 9060 XT. Those are frames drawn by the engine, before frame generation. [See the numbers](#performance).

> **No game files are included.** You need your own legal copy.

## Why try it

- **Made for AMD.** FSR upscaling, ×2 frame generation, Anti-Lag 2 and, if you like to experiment, AI reflections with Ray Regeneration.
- **Ray tracing without the headache.** One setting with four levels: Performance, Balanced, Quality and Ultra.
- **One-click “PC Calidad” (PC Quality) preset.** Almost everything on Ultra, tuned to stay above roughly 28 real FPS while driving through the city.
- **Benchmark your own PC.** Crowds, a storm, a chase and explosions, started from the launcher itself.
- **Ready before you play.** It converts the game once and prepares shaders and textures for your GPU.
- **Looks after your save.** One automatic backup per day of play, restore from the launcher, protections against known crashes, and a stable mode for when something goes wrong.
- **A launcher you can understand.** Search, an explanation for every option and two themes. The launcher is in Spanish for now.
- **No small print.** Every option we have measured says what it costs, and known issues [are written down](source/docs/hntr-problemas.md#defectos-conocidos) (in Spanish).
- **One folder.** Settings, saves, mods and logs together. Move it whenever you want.
- **Free and open source.** GPL 3.0, with the code right here.

| Graphics | Lighting and ray tracing |
| --- | --- |
| ![Graphics section](source/docs/imagenes/lanzador-graficos.jpg) | ![Lighting and ray tracing section](source/docs/imagenes/lanzador-rayos.jpg) |

Interface screenshots with sample data.

## Getting started

1. Download `HNTR-…-windows-x64.zip` from [the latest release](https://github.com/MesshM/HNTR/releases/latest) and unzip it anywhere except AppData.
2. Open `HNTR.exe` and choose the folder with your copy of the game.
3. Press **Preparar** (Prepare). It takes a long time and you only do it once; you can pause and continue later.
4. Press **Jugar** (Play).

The programs are not signed, so Windows may warn you when you open them. The release page has the SHA-256 hash to check your download. Would you rather build it yourself? [Here is how](#building).

### Requirements

| | |
| --- | --- |
| System | 64-bit Windows 11, on an NTFS drive |
| GPU | Radeon with ray tracing and mesh shaders. Tested on a 16 GB RX 9060 XT; untested on any other |
| CPU | x86-64 with AVX2 |
| Space | About 65 GB free on top of the game; an NVMe SSD is best |
| Game | Your own copy, Series X version 1.0.2.1 |
| Components | [Visual C++ 2015–2022 (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe) and WebView2, which Windows 11 already includes |

## Testers wanted

HNTR has only been tested on **one** PC: RX 9060 XT and Ryzen 7 5700X. If you have another Radeon with ray tracing, your test is worth a lot.

[Open an issue](https://github.com/MesshM/HNTR/issues/new) and tell us:

- your GPU, CPU and resolution;
- the FPS shown by **F9** with frame generation off;
- what breaks or looks wrong, with a screenshot if you can.

Check `crash.dmp` and any log before attaching them: they may contain data from your PC.

## Performance

16 GB Radeon RX 9060 XT and Ryzen 7 5700X, at 2560×1440 with HDR, FSR Quality and ×2 frame generation. These are **real FPS**, not counting generated frames.

| Scene | Real FPS | 1% low | With “PC Calidad” |
| --- | --- | --- | --- |
| Coast | **49.1** | 42.8 | 45.9 / 40.1 |
| Foggy countryside | **41.9** | 37.6 | 40.4 / 36.7 |
| Downtown at night | **42.9** | 37.3 | 39.9 / 34.7 |
| Indoors | **43.4** | 32.6 | 43.3 / 33.3 |
| City, driving | **37.6** | 28.3 | 37.2 / 28.8 |

The baseline is the PS5 Pro preset with FSR Quality and a few extras (six runs); “PC Calidad” is a single run. These are automatic camera routes, with HNTR compiled specifically for Zen 3. [Method, full tables and what is still untested](source/docs/hntr-mediciones.md) (in Spanish).

**New in 1.5.0, experimental:** a second engine, Vulkan, with its own AMD driver. Choose it under Avanzado; it lives in its own folder and leaves DirectX 12 untouched. In the built-in benchmark DirectX 12 is better overall (chase, 1% low: 25.7 FPS against 19.5) and Vulkan wins in the mirrors scene. The same benchmark now measures both. [Figures](source/docs/hntr-mediciones.md#los-dos-motores) (Spanish). [What it is and what it lacks](source/docs/hntr-vulkan.md) (Spanish).

**New in 1.4.0:** after a fiery explosion, HNTR could stay slow until you closed the game. Fixed: in the test chase, with “PC Calidad”, the 1% low goes from 22 to 26 FPS whenever that effect shows up. Everywhere else it performs like 1.3.0.

## Keys

| Key | What it does |
| --- | --- |
| F9 | FPS counter: off, simple or full |
| F10 | In-game settings; frees the mouse |
| Shift+F10 | Classic menu |
| Alt+Enter | Borderless window |
| Alt+Tab | Frees the mouse |

If you change HDR, use **Sistema → Volver a preparar** to rebuild the shaders.

## Building

You need Visual Studio 2022 with C++, the Windows SDK, Rust, Node.js, pnpm, Git and PowerShell 7.4 or later. From `source`:

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR -Juego 'D:\Games\MyGame'
```

The Vulkan engine also needs LLVM, glslang, WinFlexBison and Python 3 ([details](source/docs/hntr-vulkan.md#compilar), in Spanish); add `-SinVulkan` to leave it out.

It builds for your CPU, installs to that folder, prepares the game and deletes the intermediate files. The third-party DLLs listed [here](README.md#componentes-que-no-están-en-el-repositorio) must already be in the destination folder.

## Credits and license

HNTR is based on LarpMoreBetter 0.9.1, itself based on larp-frontier by CuddlyBlanket. The FPS counter comes from VODKA and the launcher design from Vodka Continued, both by skuza and contributors. Crash protections come from Suspect and its sources; part of the tree distance feature, from Coroq. GPU readings use AMD's ADLX interface. The full list is in [CREDITS.md](source/CREDITS.md).

Released under the [GPL 3.0 or later](LICENSE.md). Third-party components keep their own licenses. Not affiliated with AMD, Microsoft or the authors of any game.
