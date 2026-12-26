# HNTR 0.9.2 · AMD · r2

Variante local experimental de VODKA. Conserva la licencia y los créditos del proyecto en Run y source. Usa el mismo directorio del juego. No distribuyas esta carpeta, contiene datos personales y cachés.

## HNTR Vulkan para Windows

El juego ya funciona en Vulkan como opción experimental, sobre vkd3d-proton. Se elige en Ajustes → Avanzado → API gráfica y se aplica al iniciar el juego. En la prueba fue entre un 14 y un 21 % más lento que DirectX 12, que sigue siendo el valor inicial. Solo usa FSR, para escalar y para generar cuadros. Tiene su propia caché de shaders, así que la primera preparación tarda más y puede haber tirones al ver materiales nuevos. Para volver, elige DirectX 12. Las partidas son las mismas en ambas.

- [Cómo funciona, pruebas y medidas](source/docs/development/hntr-vulkan-vkd3d.md)
- [Estudio de viabilidad y requisitos](source/docs/development/hntr-vulkan.md)
- [Plan de tareas](source/docs/development/hntr-vulkan-tareas.md)
- [Avance de VK-04](source/docs/development/hntr-vulkan-vk04.md)
- [Decisiones y carencias de VK-02](source/docs/development/hntr-vulkan-vk02.md)
- [Raíz del código de HNTR](source/README.md)

## Abrir

- HNTR.lnk y HNTR.cmd abren el lanzador con la última selección guardada. El valor inicial es AMD. En Ajustes → Avanzado → HNTR · AMD, elige uno de los ocho perfiles o cambia los siete interruptores por separado. Se aplican al próximo inicio del juego. Los accesos específicos precargan su perfil en pantalla.
- HNTR Control.cmd abre el mismo binario sin las opciones experimentales.
- Cierra por completo el juego y el lanzador antes de cambiar de perfil. Evita abrir VODKA a la vez.
- Los ejecutables de Run mantienen sus nombres internos por compatibilidad. El actualizador integrado de la distribución original queda deshabilitado en HNTR.

## Datos y caché

Private contiene copias de datos, controles y caché tomadas antes de las pruebas. Las partidas y ajustes de HNTR evolucionan por separado. El lanzador guarda su configuración y sus registros en Run. Las rutas de configuración son absolutas. Mantén esta carpeta en su ubicación actual.

El ejecutable nuevo puede renovar el manifiesto de arranque. La caché del controlador depende también del hardware y la versión del driver. No borres la caché para comparar. La traducción y los reemplazos de shaders se mantienen. No se desactivan las protecciones de ray tracing de AMD.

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

Los accesos adicionales están en Profiles. Si aparecen errores gráficos o cierres, vuelve a Control. Prueba CPU si quieres aislar el efecto de la escritura directa. Async Compute conserva la configuración del lanzador.

## Comparar

1. Calienta cada perfil una vez. Para medir, repite la misma escena y recorrido con idénticos ajustes al menos tres veces por perfil, alternando el orden.
2. Abre Resumen.cmd tras cada sesión. Lee el registro actual sin modificarlo. Muestra medianas de intervalos de unos cinco segundos con al menos 4.000 llamadas de dibujo por cuadro. P95 y P99 son medianas de percentiles por intervalo. Pico es el máximo observado. No son percentiles globales. El filtro no identifica escenas ni descarta todas las cargas. Una rotación del registro puede cortar una sesión.
3. Compara FPS base, P95, P99 y picos. XeSS puede mostrar más imágenes que los cuadros base. Comprueba también el tiempo de arranque por separado.
4. Revisa en una pasada aparte imágenes y movimiento en la misma escena, especialmente reflejos, sombras, geometría, texturas y transiciones.

## Implementación

El planificador de source/crates/larp-gpu/src/pipeline/make.rs adapta la idea de priorizar trabajo histórico de Darner a las estructuras de VODKA. No importa cachés ajenas. El acceso a VRAM usa el soporte D3D12 de VODKA como alternativa local a la estrategia Vulkan de PengVIn. Los perfiles están en source/launcher/src-tauri/src/platform/windows/hntr.rs. No se han portado los rangos fijos de Linux ni el sistema multiproceso de Darner.

Los registros y pruebas locales están en Checks. El rendimiento y la equivalencia visual en partida están pendientes de tus pruebas.
