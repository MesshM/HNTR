# HNTR · AMD

Motor y lanzador para Ryzen y Radeon RDNA 4 en Windows 11, sobre LarpMoreBetter 0.9.1. Usa DirectX 12. Conserva la licencia GPL-3.0 y los créditos de los proyectos en los que se basa ([créditos](source/CREDITS.md)).

## Dónde está cada cosa

- **La aplicación** vive entera en una sola carpeta, por ejemplo `C:\Games\HNTR`: ajustes (`lmb.toml`), partidas (`data`), caché, registros, mods y texturas preparadas. No usa AppData. Se puede mover a donde quieras.
- **El código** está en `source`. El lanzador está en `source/launcher-hntr` y usa la biblioteca de `source/launcher`.

## Usarlo

1. Abre `HNTR.exe`.
2. La primera vez, elige la carpeta de tu juego y pulsa **Preparar**. Se hace una sola vez y usa unos 65 GB. Se puede pausar.
3. Pulsa **Jugar**. En el juego, F9 muestra el contador de FPS y F10 abre los ajustes.

Si cambias HDR, prepara otra vez los shaders desde Sistema.

## Compilarlo

Desde `source`, en PowerShell. Compila y copia el resultado en la carpeta que indiques:

```powershell
pwsh -File scripts\compilar-hntr.ps1 -Destino C:\Games\HNTR
```

## Mejoras previstas

Anti-Lag 2, ritmo de cuadros, PGO y FSR Ray Regeneration están descritas, con sus pruebas, en [el plan de mejoras](source/docs/hntr-plan-mejoras.md).
