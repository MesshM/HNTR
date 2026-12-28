# HNTR: plan de mejoras sobre LarpMoreBetter (solo AMD)

Equipo: RX 9060 XT 16 GB (RDNA 4), Ryzen 7 5700X, Windows 11, 2560×1440 HDR, FSR Calidad (≈1712×960), generación FSR ×2, trazado de rayos activado.

Meta: 35 FPS base estables sin perder calidad. Punto de partida, medido con la versión anterior (VODKA r6): media 33–35 FPS y 1 % más lento 23–27. Referencia de la base nueva (27-12-2026, DirectX 12, `fast-drive`, provisional porque había otros programas trabajando): media 38,5–39,2 FPS y 1 % más lento 27,5–29,1, salvo una pasada a 150 km/h alterada que dio 37,6 y 22,8.

HNTR usa solo DirectX 12.

Fuentes: informes de Codex y Antigravity sobre el código 0.9.1 (26-12-2026). Lo marcado «estimado» no está medido. Los números de línea de los informes son de antes de quitar NVIDIA.

## Cómo se prueba todo

1. Mismo recorrido, mismos ajustes y hora del juego; tres pasadas con el cambio y tres sin él, alternadas. Se descarta la primera (caché fría).
2. Se anotan FPS base medio, 1 % más lento, p99 del tiempo de cuadro, FPS mostrados y latencia de PresentMon (`msUntilDisplayed`, `msClickToPhoton` si está disponible).
3. Calidad: capturas del mismo sitio y vídeo corto en lluvia, agua, cristal, noche y conducción rápida. Se buscan estelas, parpadeos y pérdida de detalle.
4. Estabilidad: una pasada de 20 minutos antes de dejar nada activado por defecto. Un cambio anterior pasó pruebas de 40 s y luego colgó la gráfica.
5. Cada mejora lleva interruptor y va en su propio commit. Si no pasa su condición, se deja apagada o se quita.

## Orden de trabajo

| # | Mejora | Qué se espera | Se descarta si |
|---|---|---|---|
| 0 | Medir la base nueva | Hecho el 27-12-2026 (provisional) | — |
| 1 | Anti-Lag 2 (DX12) | Menos retraso: 20–40 ms (estimado) | Mejora < 2 ms, o el 1 % lento baja más de 2 % |
| 2 | Cola de presentación más corta | Hasta un cuadro menos de retraso | El 1 % lento baja > 1,5 FPS sin ganar 10 ms |
| 3 | PGO y Zen 3 regrabados | Ya dio +2,7 % de media y ≈ +10 % en el 1 % lento | No mejora el 1 % lento en un recorrido distinto |
| 4 | Menos espera del hilo que traduce | 1–3 ms (estimado) | Gana < 0,5 ms |
| 5 | Subidas por cuadro agrupadas | +1,5 FPS en los peores momentos en la r6 | Empeora escenas tranquilas |
| 6 | FSR Ray Regeneration | Reflejos más limpios; no da FPS | Cuesta > 0,5 ms netos o deja más estelas que el filtro del juego |
| 7 | Auditoría de FSR: jitter, exposición, máscaras | Menos parpadeo sin coste | Sin mejora visible o con coste |
| 8 | Descriptores, barreras y BLAS | Menos tirones | Ver detalle |

## 1. Anti-Lag 2

- SDK oficial de AMD, licencia MIT: `GPUOpen-LibrariesAndSDKs/AntiLag2-SDK`. Es solo una cabecera; el trabajo lo hace el controlador.
- `Initialize` tras elegir la gráfica. Si no devuelve `S_OK`, queda apagado y se dice en el registro.
- `Update` una vez por cuadro real, justo antes de que el juego lea la entrada. Nunca en cada lectura del mando.
- `MarkEndOfFrameRendering` una vez por cuadro real, tras enviar el dibujo y antes de generar cuadros.
- `SetFrameGenFrameType` justo antes de cada presentación: verdadero en los generados y falso en los reales. El motor presenta por su cuenta, sin la cadena de AMD, así que hay que marcarlos a mano.
- Un solo dueño del límite de FPS: el del motor o el de Anti-Lag, no los dos.
- Ajuste en F10 y en el lanzador: apagado / activado.
- Prueba propia: monitor de AMD (`Alt+Mayús+L`), la cola debe quedar entre 1 y 2 cuadros.

## 2. Presentación y ritmo de cuadros

- Probar latencia máxima 1 frente a 2 y uno o dos cuadros reales en cola.
- Mover la espera del limitador a antes de leer la entrada.
- Comprobar que se presenta en modo de volteo independiente.
- Con 23–27 FPS base salen 46–54 generados, cerca del límite inferior habitual de FreeSync (48 Hz): conviene mirar ahí los microtirones.

## 3–5. Procesador

- PGO: grabar conduciendo por calles densas, con carga de ciudad y rayos; comparar en otro recorrido.
- Traductor (`list/thin.rs`): dar prioridad a la grabación más antigua que bloquea el envío. Más hilos no: ya se usan unos 13 de 16.
- Subidas: agrupar las de cada cuadro y comparar con memoria directa de la gráfica (`GPU_UPLOAD`).

## 6. FSR Ray Regeneration

- **Hecha, experimental y apagada (27-12-2026):** falla un reflejo y cuesta entre 4 y 5,4 ms. Estado en `hntr-fsr-y-ray-regeneration.md`.
- Solo DX12 y RDNA 4. Va en `rr_frontdoor.rs`, donde el motor ya ve el reflejo en bruto. Los ganchos que alimentaban la versión de NVIDIA se quitaron, pero las guías (`rrdecode`, `rrhit`, `gbuffer`) siguen ahí, apagadas.
- Primera versión: solo reflejos indirectos a resolución completa. Falta el movimiento en profundidad (`motionVectors.z`) y convertir las normales al formato de AMD.
- Coste publicado por AMD en una RX 9070 XT: 2,57 ms a 1080p para esa señal. En la RX 9060 XT se estiman 3,5–5,5 ms a 1712×960. Solo compensa si sustituye las tres pasadas del filtro del juego.
- Es una opción de calidad y nace apagada.
- Las DLL de AMD no se guardan en el repositorio: su licencia es distinta de la GPL del proyecto. Se cargan desde la carpeta del programa.

## 8. Otras, con su condición

- Reutilizar tablas de descriptores idénticas: fuera si copia menos de un 10 % menos.
- Reaprovechar memoria de las barreras: fuera si el p99 no cambia.
- Evitar reconstrucciones de BLAS innecesarias: fuera si el trazado se vuelve más lento.

## Descartado por ahora

Más hilos de traducción sin medir dependencias, desactivar SMT, prioridades altas permanentes, bajar más la resolución, cola asíncrona dedicada a la generación (ya se probó) y reescrituras con SER u OMM, que RDNA 4 no acelera en hardware.
