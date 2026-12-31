# Vulkan: el segundo motor

Añadido en la 1.5.0. **Experimental: sin medir ni jugar en una RX 9060 XT.** De fábrica se usa DirectX 12.

## Qué es

HNTR trae dos motores y el lanzador abre uno u otro, según **Ajustes → Avanzado → API gráfica**:

| | DirectX 12 | Vulkan |
|---|---|---|
| De dónde sale | HNTR | [WingVIn](../motor-vulkan/docs/WINGVIN.md) 0.1.22, que es PengVIn para Windows |
| Controlador gráfico | El de AMD | Uno propio: Mesa (RADV) con los parches de WingVIn |
| Qué lee | El juego convertido y las texturas de `packs` | El juego original; descomprime las texturas mientras juegas |
| Dónde guarda | `cache`, `packs`, `data` | Todo en `vulkan` |
| Ajustes dentro del juego | F10 | Su menú de pausa |
| Contador | F9 | F3 |

No es un cambio de API dentro del mismo motor: el de HNTR está hecho sobre Direct3D 12 y no puede dibujar con Vulkan.

## La primera vez

1. Elige **Vulkan** en Avanzado.
2. En Inicio, pulsa **Preparar Vulkan**. Se puede pausar. Hace tres cosas:
   - si usas FSR, lo descarga de los servidores de AMD;
   - copia tus partidas a `vulkan\saves`; las originales solo se leen;
   - prepara sus shaders en `vulkan\cache`.
3. Pulsa **Jugar**.

Volver a DirectX 12 no obliga a preparar nada: lo suyo sigue donde estaba. Una actualización del motor o del controlador de Vulkan sí pide preparar Vulkan otra vez.

## Qué ajustes de HNTR usa

Resolución, modo de ventana, HDR, sincronía vertical, escalado FSR con su calidad y generación de cuadros. Se le pasan cada vez que juegas y mandan sobre los suyos. Lo demás se cambia en su menú de pausa y queda en `vulkan\config.toml`.

No le llegan los mods, los preajustes, Ray Regeneration, los arreglos de HNTR ni el modo estable. «Abrir en modo estable» abre DirectX 12. La prueba de rendimiento solo mide DirectX 12.

## Partidas

Cada motor sigue con las suyas. **Lo que avances en Vulkan no pasa a DirectX 12.** Para llevar otra vez las de DirectX 12 a Vulkan: Partidas → **Copiar mis partidas a Vulkan**. Las que se sustituyan quedan en `saves-before-import`.

Las copias automáticas diarias son de DirectX 12. De `vulkan\saves`, haz copia tú.

## Si falla

- El registro es `logs\vulkan.log`; el de la partida anterior, `logs\vulkan-anterior.log`.
- El controlador se prueba en un programa aparte antes de abrir el juego. Si tu versión de AMD no lo admite, se avisa y el juego no se abre.
- **Sistema → Espacio → Caché de Vulkan → Borrar** quita solo su caché.

## Cambios sobre WingVIn

La copia entró sin cambios en un commit aparte. HNTR le quita los mods y el lanzador, y le añade dos cosas: `shaders --json`, para enseñar el progreso, e `import-saves`.

## Compilar

`compilar-hntr.ps1` lo incluye; `-SinVulkan` lo deja fuera. Pide Visual Studio con C++, LLVM, glslang y WinFlexBison. Para saber qué falta:

```powershell
pwsh -File scripts\compilar-vulkan.ps1 -SoloMirar
```

El controlador se compila la primera vez y se reutiliza mientras no cambien sus parches.
