# HNTR 0.9.2 · AMD · r6

Variante experimental de VODKA para Ryzen y Radeon RDNA 4. Conserva la licencia y los créditos del proyecto en source. Usa el mismo directorio del juego.

## HNTR Vulkan para Windows

El juego ya funciona en Vulkan como opción experimental, sobre vkd3d-proton. Se elige en Ajustes → Avanzado → API gráfica y se aplica al iniciar el juego. Es el foco del proyecto. Desde la r5 rinde un 11,7 % más en un recorrido fijo a gran velocidad (34,6 FPS base) y queda cerca de DirectX 12 (37,4 con la r4), que sigue siendo el valor inicial. La r6 sube los peores momentos de ese recorrido alrededor de 1,5 FPS. Solo usa FSR, para escalar y para generar cuadros. Tiene su propia caché de shaders, así que la primera preparación tarda más y puede haber tirones al ver materiales nuevos. Para volver, elige DirectX 12. Las partidas son las mismas en ambas.

- [Cómo funciona, pruebas y medidas](source/docs/development/hntr-vulkan-vkd3d.md)
- [Estudio de viabilidad y requisitos](source/docs/development/hntr-vulkan.md)
- [Plan de tareas](source/docs/development/hntr-vulkan-tareas.md)
- [Avance de VK-04](source/docs/development/hntr-vulkan-vk04.md)
- [Decisiones y carencias de VK-02](source/docs/development/hntr-vulkan-vk02.md)
- [Raíz del código de HNTR](source/README.md)

## Instalación y carpetas

HNTR es una aplicación propia. No comparte carpetas con VODKA. Aquí solo está el código.

- Programa en `%LOCALAPPDATA%\HNTR`. Se abre con el acceso HNTR del escritorio o de Inicio.
- Ajustes, partidas, caché y registros en `%APPDATA%\app.messhm.hntr`.
- Copias y evidencias antiguas en `%APPDATA%\app.messhm.hntr\archivo`.

`source\scripts\install-hntr.ps1` instala un paquete compilado. En Ajustes → Avanzado → HNTR · AMD, elige uno de los ocho perfiles o cambia los siete interruptores por separado. Se aplican al próximo inicio del juego. No abras VODKA a la vez.

No borres la caché para comparar. La caché del controlador depende también del hardware y de la versión del driver.

## Perfiles

| Acceso | Cambios frente a Control |
| --- | --- |
| AMD | CPU + VRAM |
| CPU | Limita trabajo especulativo ante presión, reutiliza cálculos de tamaño DXR y activa PRELOAD |
| PRELOAD | Adelanta cómputo y prioriza pipelines gráficos históricos en precarga completa con historial |
| VRAM | Solicita escritura directa por segmentos si el adaptador la admite. Conserva la ruta de copia |
| 6T | Limita a seis los traductores en una CPU de 16 hilos con selección automática. Mantiene ocho hilos de grabación |
| QUEUE | Delega envíos ordenados a un hilo dedicado cuando la ruta lo admite |
| ALL | AMD + 6T + QUEUE, experimental. No se presupone que sea más rápido |

Si aparecen errores gráficos o cierres, vuelve a Control. Prueba CPU si quieres aislar el efecto de la escritura directa. Async Compute conserva la configuración del lanzador.

## Comparar

1. Calienta cada perfil una vez. Para medir, repite la misma escena y recorrido con idénticos ajustes al menos tres veces por perfil, alternando el orden.
2. Ejecuta `source\scripts\resumen-hntr.ps1` tras cada sesión. Lee el registro actual sin modificarlo. Muestra medianas de intervalos de unos cinco segundos con al menos 4.000 llamadas de dibujo por cuadro. P95 y P99 son medianas de percentiles por intervalo. Pico es el máximo observado. No son percentiles globales. El filtro no identifica escenas ni descarta todas las cargas. Una rotación del registro puede cortar una sesión.
3. Compara FPS base, P95, P99 y picos. XeSS puede mostrar más imágenes que los cuadros base. Comprueba también el tiempo de arranque por separado.
4. Revisa en una pasada aparte imágenes y movimiento en la misma escena, especialmente reflejos, sombras, geometría, texturas y transiciones.

## Implementación

El planificador de source/crates/larp-gpu/src/pipeline/make.rs adapta la idea de priorizar trabajo histórico de Darner a las estructuras de VODKA. No importa cachés ajenas. El acceso a VRAM usa el soporte D3D12 de VODKA como alternativa local a la estrategia Vulkan de PengVIn. Los perfiles están en source/launcher/src-tauri/src/platform/windows/hntr.rs. No se han portado los rangos fijos de Linux ni el sistema multiproceso de Darner.

[Mediciones y límite de rendimiento](source/docs/development/hntr-rendimiento.md). La mejora y la equivalencia visual en partida están pendientes de tus pruebas.
