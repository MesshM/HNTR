# Vulkan: el segundo motor

Añadido en la 1.5.0. **Experimental.** De fábrica se usa DirectX 12, que va mejor en conjunto.

En una RX 9060 XT: el controlador carga, prepara unos 63.000 shaders en 3 minutos, abre una partida copiada y completa la prueba de rendimiento. Con los mismos ajustes, el 1 % más lento es más bajo que con DirectX 12 en seis de las siete escenas y usa unos 3 GB más de memoria de vídeo ([medidas](hntr-mediciones.md#los-dos-motores)). En diez arranques se colgó la gráfica una vez. **Sin probar:** jugar un rato largo, misiones, el mando y otras gráficas.

## Qué es

HNTR trae dos motores y el lanzador abre uno u otro, según **Ajustes → Avanzado → API gráfica**:

| | DirectX 12 | Vulkan |
|---|---|---|
| De dónde sale | HNTR | [WingVIn](../motor-vulkan/docs/WINGVIN.md) 0.1.22, que es PengVIn para Windows |
| Controlador gráfico | El de AMD | Uno propio: Mesa (RADV) con los parches de WingVIn |
| Qué lee | El juego convertido y las texturas de `packs` | El juego original; descomprime las texturas mientras juegas |
| Dónde guarda | `cache`, `packs`, `data` | Todo en `vulkan` |
| Ajustes en el lanzador | Los de HNTR | Los de WingVIn, en español |
| Ajustes dentro del juego | F10 | Su menú de pausa |
| Contador | F9 | F3 |

No es un cambio de API dentro del mismo motor: el de HNTR está hecho sobre Direct3D 12 y no puede dibujar con Vulkan.

## La primera vez

1. Elige **Vulkan** en Avanzado.
2. En Inicio, pulsa **Preparar Vulkan**. Se puede pausar. Hace tres cosas:
   - descarga de internet los componentes que pidan tus ajustes y falten: FSR, su generación de cuadros, XeSS, XeFG, Apex NR o Ray Regeneration, cada uno de quien lo hace;
   - copia tus partidas a `vulkan\saves`; las originales solo se leen;
   - prepara sus shaders en `vulkan\cache`.
3. Pulsa **Jugar**.

Volver a DirectX 12 no obliga a preparar nada: lo suyo sigue donde estaba. Una actualización del motor o del controlador de Vulkan sí pide preparar Vulkan otra vez.

## Ajustes

Con Vulkan elegido, **Ajustes** enseña los del propio motor, en sus grupos: escalado, generación de fotogramas (FSR de ×2 a ×5, XeFG y Apex NR), trazado de rayos, Ray Regeneration, reflejos, gráficos del juego, mando, contador y los demás. La lista, los valores y los requisitos los da el motor (`hntr-vulkan.exe settings`), así que una versión nueva de WingVIn trae los suyos sin tocar el lanzador. Para volver a DirectX 12: apartado **Motor**.

- Se guardan en `vulkan\config.toml`, el mismo archivo que usa su menú de pausa. Lo que cambies en un sitio se ve en el otro.
- La primera vez empiezan con tu resolución, modo de ventana, HDR, sincronía vertical, escalado, generación y arreglo de la lluvia de DirectX 12. La calidad gráfica no se copia: elige un preajuste o cambia cada opción. Después cada motor lleva los suyos.
- No salen la pantalla de inicio de WingVIn (HNTR abre el juego sin ella), DLSS (es de NVIDIA), el filtro neuronal (usa un modelo de NVIDIA), las carpetas ni el reparto de teclas, que se cambia en el menú de pausa.

No le llegan los mods, los preajustes de HNTR, sus arreglos ni el modo estable. «Abrir en modo estable» abre DirectX 12.

## Prueba de rendimiento

**Rendimiento → Empezar prueba** mide el motor elegido, con sus ajustes. Los dos pasan por las mismas siete escenas, del mismo archivo de recorrido: cámara, hora, clima, gente, tráfico y explosiones. El historial dice con qué motor se hizo cada prueba.

No son idénticos en todo: DirectX 12 empieza una partida nueva y Vulkan parte de una copia temporal de tu guardado automático, así que hace falta tener uno. Los coches y la gente concretos cambian en cada pasada.

## Partidas

Cada motor sigue con las suyas. **Lo que avances en Vulkan no pasa a DirectX 12.** Para llevar otra vez las de DirectX 12 a Vulkan: Partidas → **Copiar mis partidas a Vulkan**. Las que se sustituyan quedan en `saves-before-import`.

Las copias automáticas diarias son de DirectX 12. De `vulkan\saves`, haz copia tú.

## Si falla

- El registro es `logs\vulkan.log`; el de la partida anterior, `logs\vulkan-anterior.log`.
- El controlador se prueba en un programa aparte antes de abrir el juego. Si tu versión de AMD no lo admite, se avisa y el juego no se abre.
- **Sistema → Espacio → Caché de Vulkan → Borrar** quita solo su caché.

## Cambios sobre WingVIn

La copia entró sin cambios en un commit aparte. HNTR le quita los mods, el lanzador y dos programas de Linux, y le añade la prueba de rendimiento (`route/hntr.rs`) y tres órdenes: `settings`, que da y cambia sus ajustes (`hntr_settings.rs`, con la traducción que faltaba en `hntr_es.po`); `shaders --json`, para enseñar el progreso; e `import-saves`.

## Compilar

`compilar-hntr.ps1` lo incluye; `-SinVulkan` lo deja fuera. Pide Visual Studio con C++, LLVM (con `lld-link`), glslang con el nombre `glslangValidator` a la vista, WinFlexBison y Python 3. Valen sus versiones portátiles si están en el `PATH`. Para saber qué falta:

```powershell
pwsh -File scripts\compilar-vulkan.ps1 -SoloMirar
```

El controlador se compila la primera vez y se reutiliza mientras no cambien sus parches.
