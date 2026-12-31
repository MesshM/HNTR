//! Los textos de cada opción del lanzador, en un solo sitio.
//! `id`, nombre, etiqueta corta, leyenda y coste (vacío si no se ha medido).

pub struct Texto {
    pub id: &'static str,
    pub nombre: &'static str,
    pub etiqueta: &'static str,
    pub leyenda: &'static str,
    pub coste: &'static str,
}

pub fn de(id: &str) -> Option<&'static Texto> {
    TEXTOS.iter().find(|t| t.id == id)
}

macro_rules! textos {
    ($($id:literal => $nombre:literal, $etiqueta:literal, $leyenda:literal $(, $coste:literal)?;)*) => {
        pub static TEXTOS: &[Texto] = &[$(Texto {
            id: $id,
            nombre: $nombre,
            etiqueta: $etiqueta,
            leyenda: $leyenda,
            coste: concat!($($coste)?),
        },)*];
    };
}

textos! {
    // Pantalla
    "display.monitor" => "Monitor", "Pantalla", "En qué pantalla se abre el juego.";
    "display.resolution" => "Resolución", "Nitidez", "Tamaño de la imagen final. Más píxeles dan más definición y piden más a la gráfica.";
    "display.window_mode" => "Modo de ventana", "Vista", "Pantalla completa, sin bordes o en ventana.";
    "display.hdr" => "HDR", "Color", "Luces más intensas y sombras con más matices. Actívalo también en Windows. Al cambiarlo hay que volver a preparar los shaders.";
    "display.hdr_auto" => "HDR automático", "Comodidad", "Usa HDR cuando Windows lo tiene activo en el monitor.";
    "display.hdr_tonemap" => "Estilo de color HDR", "Color", "Cómo se reparten luces y sombras. «Original» respeta el del juego.";
    "display.hdr_peak_nits" => "Brillo de los destellos", "Color", "Tope de brillo de soles y faros. 0 usa el dato del monitor.";
    "display.hdr_paper_white" => "Brillo de menús y blancos", "Color", "Súbelo si la interfaz se ve apagada en HDR.";
    "display.hdr_brightness" => "Brillo general HDR", "Color", "Aclara u oscurece toda la imagen en HDR.";
    "display.gamma" => "Gamma", "Contraste", "Aclara u oscurece las zonas oscuras. 15 es el valor del juego.";
    "display.vsync" => "Sincronía vertical", "Sin cortes", "Evita líneas partidas en la imagen. Puede añadir retraso y bajar los FPS.";
    "display.no_tearing" => "Bloquear desgarro", "Sin cortes", "Espera a la pantalla para no mostrar cuadros a medias, aunque la sincronía esté apagada.";
    "display.frame_pacing" => "Modo VRR", "Fluidez", "«VRR automático» ajusta el juego a un monitor FreeSync y apaga la sincronía vertical.";
    "display.frame_rate" => "Límite de FPS", "Estabilidad", "Un tope para un ritmo más regular y menos calor. 0 es sin límite.";
    "display.sync_interval" => "Refrescos por cuadro", "Avanzado", "Reparte cada cuadro en 1 a 4 refrescos de la pantalla. 0 lo decide el juego.";
    "display.background_fps" => "FPS al minimizar", "Ahorro", "Baja el ritmo mientras estás en otra ventana.";
    "display.menu_fps_limit" => "Límite en pausa y mapa", "Ahorro", "Tope de FPS en la pausa y el mapa, para que la gráfica no trabaje de más. 0 es sin tope; 60 va bien.";

    // Gráficos
    "meta.profile" => "Preajuste", "Un clic", "Deja el conjunto listo de golpe y después puedes retocarlo. Cambia también el escalado y la generación.";
    "meta.console" => "Valores de partida", "Base", "De qué consola salen los ajustes que no toques.";
    "graphics.texture_detail" => "Ahorro de texturas", "Memoria", "Usa texturas más simples si la memoria de vídeo se llena. De cerca se ven más borrosas.";
    "graphics.texture_bias" => "Nitidez de texturas lejanas", "Distancia", "Valores bajos: más detalle y posible centelleo. Valores altos: imagen más suave.";
    "graphics.screen_res_textures" => "Texturas para tu resolución", "Detalle", "Carga las texturas para la resolución de tu pantalla y no para la interna del escalado. Casi no cuesta FPS; en las pruebas a 1440p no se vio diferencia.";
    "graphics.aniso_16" => "Suelos y paredes nítidos", "16×", "Las texturas se mantienen claras también vistas de lado.";
    "graphics.view_distance" => "Distancia de dibujado", "Horizonte", "Retrasa el cambio a modelos simples. Más distancia: menos saltos a la vista y más carga para el equipo.";
    "graphics.traffic_density" => "Tráfico", "Vehículos", "Si lo bajas, habrá menos coches circulando y aparcados en la calle. El 100 % mantiene el tráfico original.", "Medido conduciendo, con tráfico y peatones al 50 %: 1 FPS real más. Al 75 % apenas se nota.";
    "graphics.crowd_density" => "Peatones", "Personas", "Si lo bajas, habrá menos gente en la calle. El 100 % mantiene la cantidad original de peatones.", "Medido junto con el tráfico: los dos al 50 % dan 1 FPS real más conduciendo.";
    "graphics.tree_distance" => "Distancia de árboles", "Vegetación", "Los árboles mantienen su modelo detallado hasta más lejos. Casi no cuesta FPS; en las pruebas no se vio diferencia.";
    "graphics.tree_tessellation" => "Relieve de árboles", "Detalle", "Troncos y ramas con más volumen.";
    "graphics.directional_shadow_quality" => "Sombras del sol", "Calidad", "Más definición en las sombras al aire libre.";
    "graphics.local_shadow_quality" => "Sombras de farolas y focos", "Calidad", "Más definición en las sombras de las luces artificiales.";
    "graphics.soft_shadows" => "Sombras suaves", "Realismo", "Bordes que se difuminan con la distancia.";
    "graphics.hair_tile_shadows" => "Sombras del pelo", "Personajes", "El pelo se oscurece a sí mismo y gana volumen.";
    "graphics.water_quality" => "Agua", "Calidad", "Olas y superficie más ricas.";
    "graphics.volumetrics_quality" => "Niebla y haces de luz", "Ambiente", "Niebla, humo y rayos de sol más definidos.";
    "graphics.fog_smooth" => "Niebla limpia", "Ambiente", "Quita el rayado que dejan la niebla y el humo delante de los árboles y otros detalles.", "Medido: no cambia los FPS.";
    "graphics.motion_blur" => "Desenfoque al moverte", "Cine", "Difumina los giros rápidos. Apágalo para ver nítido.";
    "graphics.motion_blur_scale" => "Fuerza del desenfoque", "Cine", "Cuánto se alarga la estela del desenfoque. 1 es lo del juego.";
    "graphics.motion_blur_limit" => "Estela máxima", "Cine", "La estela más larga que se llega a dibujar. 16 es lo del juego.";
    "graphics.depth_of_field" => "Fondo desenfocado", "Cine", "Enfoca al protagonista y suaviza lo lejano.";
    "graphics.vignette" => "Bordes oscuros", "Cine", "Oscurece las esquinas de la imagen.";
    "graphics.aim_vignette" => "Bordes oscuros al apuntar", "Cine", "Oscurece los bordes al apuntar y a gran velocidad.";
    "graphics.heatwave" => "Aire caliente", "Efecto", "Distorsión del aire sobre el asfalto y el fuego.";
    "graphics.taa" => "Suavizado del juego", "Avanzado", "Quita dientes de sierra cuando no hay escalado. 0 lo apaga.";
    "graphics.scaling_mode" => "Escala interna del juego", "Avanzado", "Resolución a la que dibuja el juego. Solo cuenta con el escalado apagado.";

    // Escalado y fotogramas
    "graphics.upscaler" => "Escalado", "Más FPS", "Dibuja menos píxeles y reconstruye la imagen. En una gráfica AMD, elige FSR.";
    "graphics.upscaler_mode" => "Modo de escalado", "Imagen o fluidez", "Calidad se ve más nítida; Equilibrado y Rendimiento dan más FPS.", "Medido frente a Calidad: Equilibrado +7 % de FPS, Rendimiento +13 %.";
    "graphics.sharpening" => "Enfoque de imagen", "Nitidez", "Realza los bordes después de escalar. Demasiado deja halos.";
    "graphics.fg_backend" => "Generador de fotogramas", "Fluidez", "Quién crea los fotogramas intermedios. «Automático» usa FSR en AMD.";
    "graphics.fg_multiplier" => "Fotogramas generados", "Fluidez", "×2 añade un fotograma generado a cada uno real. El movimiento se ve más fluido, pero la respuesta sigue la de los FPS reales.", "Medido con FSR ×2: sin generar hay un 11 % más de FPS reales y la mitad en pantalla.";
    "graphics.fg_camera" => "Datos de cámara", "Avanzado", "«Real» usa la cámara del juego; «Proyección», solo si ves fallos en los fotogramas generados.";
    "graphics.ui_half" => "Resolución de la interfaz", "Avanzado", "«Del juego» respeta su tamaño; «No» la dibuja completa.";

    // Iluminación y rayos
    "raw_block.lighting_quality" => "Luz general", "Calidad", "Nivel de detalle de la iluminación del juego.";
    "raw_block.global_illumination_quality" => "Luz rebotada", "Trazado", "La luz que se refleja de unas superficies a otras. «Ultra» activa además su trazado Ultra: pide bastante más gráfica y memoria de vídeo.";
    "graphics.reflection_quality" => "Reflejos", "Calidad", "Charcos, cristales y carrocerías más fieles.";
    "raw_block.rt_directional_shadows" => "Sombras del sol con rayos", "Trazado", "Calcula las sombras del sol con trazado de rayos.";
    "raw_block.rt_local_shadows" => "Sombras de luces con rayos", "Trazado", "Calcula las sombras de farolas y focos con trazado de rayos.";
    "raw_block.bvh_quality" => "Detalle de la escena para rayos", "Avanzado", "Cuánta geometría ven los rayos.";
    "graphics.rt_quality" => "Calidad del trazado de rayos", "Trazado", "Un solo mando para la luz y los reflejos calculados con rayos. «Rendimiento» es lo más ligero; «Personalizada» respeta tus ajustes sueltos.", "Medido: «Equilibrado» y «Calidad» bajan menos de un 1 %. «Ultra», un 7 %, y los peores momentos un 17 %.";
    "graphics.rt_ultra" => "Limpieza de reflejos", "Imagen", "«Nítido» y «Máximo» reducen el ruido y la estela de los reflejos con rayos.";
    "graphics.ray_regeneration" => "Reflejos con IA", "AMD", "La IA de AMD (FSR Ray Regeneration) limpia los reflejos. Algún cristal puede verse mal. Necesita una RX 9000 y la DLL de AMD.", "Medido en ciudad: de 42 a 34 FPS reales.";

    // Latencia
    "graphics.anti_lag_2" => "AMD Anti-Lag 2", "Respuesta", "Reduce el retraso entre el mando y la pantalla. Solo en gráficas AMD.", "Cuesta cerca de un 1 % de FPS; la mejora de retraso no se ha medido.";
    "graphics.latency_mode" => "Frame Warp", "Experimental", "Mueve la imagen con tu último gesto antes de mostrarla. Con generación de fotogramas hay que permitirlo aparte.";
    "graphics.frame_warp_with_fg" => "Frame Warp con generación", "Experimental", "Permite usar Frame Warp y generación de fotogramas a la vez. Puede dar fallos de imagen.";

    // Interfaz
    "ui.perf_overlay" => "Contador en pantalla", "F9", "Simple: FPS, tiempo de cuadro y 1 % más lento. Completo: añade procesador y memoria.";
    "ui.panel_corner" => "Posición del contador", "Contador", "En qué esquina aparece.";
    "ui.overlay_style" => "Aspecto del menú", "F10", "Menú del juego moderno o clásico.";
    "ui.pad_chord" => "Menú desde el mando", "Atajo", "Abre los ajustes en el juego sin teclado.";
    "ui.boot_hint" => "Aviso de atajos", "Arranque", "Recuerda F9 y F10 al empezar.";
    "ui.shader_toast" => "Avisar de shaders", "Aviso", "Indica cuándo se preparan shaders mientras juegas.";
    "ui.reduce_motion" => "Menos animación", "Accesible", "Menús del juego sin movimientos.";
    "achievements.enabled" => "Logros", "Juego", "Guarda y muestra tus logros.";

    // Controles
    "controls.kbm_enabled" => "Teclado y ratón", "PC", "Juega sin mando.";
    "controls.mixed_input" => "Entrada mixta", "PC", "Mando y teclado a la vez, sin cambiar nada.";
    "controls.keyboard_driving" => "Conducir con teclado", "Coche", "W y S aceleran y frenan; Espacio es el freno de mano.";
    "controls.preset" => "Esquema de teclas", "Teclado", "Reparto de teclas listo para usar.";
    "controls.prompts" => "Iconos en pantalla", "Mando", "Botones de Xbox, PlayStation, Steam o teclas.";
    "controls.first_person" => "Primera persona", "Cámara", "Vista desde los ojos, a pie y al volante (F7).";
    "controls.first_person_fov" => "Amplitud de visión", "Cámara", "Más grados, más se ve alrededor en primera persona. 0 usa el del juego.";
    "controls.pad_first_person" => "Atajo de primera persona", "Mando", "Combinación del mando para cambiar de vista.";
    "controls.ds_haptics" => "Vibración detallada", "DualSense", "Notas suelos y golpes en las manos.";
    "controls.ds_haptics_gain" => "Fuerza de la vibración", "DualSense", "Sube o baja la vibración detallada.";
    "controls.ds_triggers" => "Gatillos con resistencia", "DualSense", "El freno y el disparo se sienten en el dedo.";
    "controls.ds_trigger_strength" => "Fuerza de los gatillos", "DualSense", "Cuánta resistencia oponen.";
    "controls.ds_trigger_rumble" => "Vibración de los gatillos", "DualSense", "Los gatillos también vibran.";
    "controls.ds_speaker" => "Altavoz del mando", "DualSense", "Algunos sonidos del juego salen del mando.";
    "controls.ds_speaker_gain" => "Volumen del altavoz", "DualSense", "Sube o baja el altavoz del mando.";
    "controls.ds_police_radio" => "Radio policial en el mando", "DualSense", "La radio de la policía suena en el mando.";
    "controls.ds_lightbar" => "Barra de luz", "DualSense", "La luz del mando acompaña al juego.";
    "controls.ds_touchpad_map" => "Mapa con el panel táctil", "DualSense", "Desliza para mover el mapa y pellizca para acercarlo.";
    "controls.ds_ps5_feel" => "Respuesta de PS5", "DualSense", "Ajustes de PS5 para el motor y las sacudidas, solo con mandos PlayStation.";

    // Contenido y arranque
    "addons.ultimate_edition" => "Ultimate Edition", "Tu contenido", "Actívalo solo si la compraste.";
    "addons.vice_city_pack" => "Vice City Pack", "Tu contenido", "Actívalo solo si lo compraste.";
    "graphics.movies" => "Vídeos al arrancar", "Arranque", "«No» te lleva antes al juego. Las escenas de la historia se ven igual.";
    "graphics.prewarm_tier" => "Preparación al abrir", "Sin tirones", "Más preparación: arranque más lento y menos parones jugando.";
    "graphics.prepared_pieces" => "Geometría preparada", "Procesador", "Usa la geometría, las animaciones y las rutas ya descomprimidas en la carpeta packs-rpf, si existe. Apagada, el juego las descomprime mientras juegas.";
    "graphics.script_fixes" => "Arreglos de misiones", "Guiones", "Corrige fallos de los guiones del juego: diálogos que no sonaban, órdenes que iban a quien no era, opciones al azar que nunca salían y tiempos de misión. No cambia tus archivos ni tus partidas.";
    "graphics.compile_speed" => "Velocidad de preparación", "Procesador", "«Máximo» termina antes y deja menos procesador libre.";

    // Avanzado y experimental
    "graphics.renderer" => "API gráfica", "Experimental", "DirectX 12 es el motor de HNTR. Vulkan es otro motor, el de WingVIn, con su propio controlador para AMD. Va en una carpeta aparte: hay que preparar sus shaders la primera vez y no toca los de DirectX 12. Al elegirlo, aquí salen sus propios ajustes: escalado, generación de fotogramas, rayos y los demás.", "Las medidas de los dos motores están en la página de la versión. De fábrica, DirectX 12.";
    "graphics.fast_waits" => "Esperas e hilos rápidos", "Procesador", "Los hilos despiertan antes y los que alimentan a la gráfica van primero. Solo con DirectX 12.", "Las medidas están en la página de la versión. Apagado de fábrica.";
    "graphics.load_ahead" => "Lectura adelantada", "Carga", "Mientras estás en el menú, lee lo que pidió la última carga. Empieza a contar desde la segunda vez que cargas y usa hasta 4 GB de RAM. Solo con DirectX 12.", "No da FPS. El tiempo de carga que ahorra no está medido.";
    "graphics.vram_limit" => "Tope de memoria de vídeo (%)", "Memoria", "Déjalo en «No»; limita solo si hay cierres por falta de memoria.";
    "graphics.card_budget" => "Memoria de vídeo del juego (MB)", "Memoria", "0 es automático. Cámbialo solo si hay cierres por memoria.";
    "graphics.stream_budget" => "Memoria para cargar texturas (MB)", "Memoria", "0 es automático. Memoria reservada para cargar el mundo mientras te mueves.";
    "graphics.low_memory" => "Poca memoria", "Equipos justos", "Recorta calidad para caber. Con 16 GB, déjalo en automático.";
    "graphics.shader_replace" => "Shaders corregidos", "Avanzado", "Usa las versiones arregladas que trae HNTR o las de tus mods.";
    "graphics.weather_fix" => "Arreglo del clima", "Recomendado", "Corrige el clima de cada estación. Déjalo activo.";
    "graphics.rain_fix" => "Arreglo de la lluvia", "Recomendado", "Recupera la lluvia en el mundo libre. Déjalo activo.";
    "graphics.water_disturber_order" => "Arreglo de las ondas del agua", "Recomendado", "Estelas y salpicaduras en el orden correcto. Déjalo activo.";
    "audio.legacy_audio_clamp" => "Sonido compatible", "Si se corta", "Actívalo solo si el sonido se corta.";
    "diag.gpu_crash_details" => "Guardar diagnóstico de cierres", "Diagnóstico", "Anota qué hacía la gráfica para explicar un cierre. Baja los FPS un 8 %: enciéndelo solo para buscar la causa.";
    "diag.safe_mode" => "Modo estable", "Diagnóstico", "Máximo 40 FPS reales y 60 en menús, sin Reflejos con IA. No cambia tus ajustes guardados. Úsalo si la gráfica cierra el juego.";

    // Ajustes internos del juego
    "raw_block.ambient_lighting_quality" => "Luz ambiental", "Interno", "Calidad de la luz que llena las zonas sin sol directo.";
    "raw_block.mirror_quality" => "Espejos", "Interno", "Calidad de lo que se refleja en los espejos.";
    "raw_block.particle_quality" => "Partículas", "Interno", "Calidad de humo, polvo y chispas.";
    "raw_block.subsurface_scatter_quality" => "Luz dentro de la piel", "Interno", "Cómo atraviesa la luz la piel y materiales parecidos.";
    "raw_block.tessellation" => "Relieve de superficies", "Interno", "Geometría añadida a suelos y objetos.";
    "raw_block.async_compute_enabled" => "Cómputo en paralelo", "Interno", "Deja al juego usar su cola de cómputo asíncrono.";
    "raw_block.alpha_transmission" => "Luz a través de hojas y tela", "Interno", "Calidad de la luz que pasa por superficies finas.";
    "raw_block.damage_models_enabled" => "Modelos con daños", "Interno", "Vehículos y objetos muestran sus desperfectos.";
    "raw_block.decal_quality" => "Marcas y pintadas", "Interno", "Calidad de manchas, huellas y calcomanías.";
    "raw_block.decoration_resolution_shift" => "Reducción de texturas de adorno", "Interno", "Cada paso reduce a la mitad las texturas de decoración.";
    "raw_block.deepsurface_quality" => "Nieve y barro", "Interno", "Detalle de los suelos que se deforman al pisarlos.";
    "raw_block.directional_screen_space_shadow_quality" => "Sombras finas del sol", "Interno", "Sombras pequeñas del sol calculadas sobre la imagen.";
    "raw_block.fur_display_quality" => "Pelaje", "Interno", "Calidad del pelo de los animales.";
    "raw_block.grass_lod" => "Distancia de la hierba", "Interno", "Hasta dónde se ve la hierba con detalle.";
    "raw_block.hair_gpu_memory_budget" => "Memoria para el pelo", "Interno", "Memoria de vídeo reservada para el pelo.";
    "raw_block.hair_simulation_quality" => "Movimiento del pelo", "Interno", "Calidad de la simulación del pelo.";
    "raw_block.tex_lod_scale_global" => "Distancia de texturas: todas", "Interno", "Multiplica hasta dónde se mantienen las texturas detalladas.";
    "raw_block.tex_lod_scale_mat_high" => "Distancia de texturas: material fino", "Interno", "Igual, para los materiales de mucho detalle.";
    "raw_block.tex_lod_scale_mat_med" => "Distancia de texturas: material medio", "Interno", "Igual, para los materiales de detalle medio.";
    "raw_block.tex_lod_scale_mat_low" => "Distancia de texturas: material simple", "Interno", "Igual, para los materiales de poco detalle.";
    "raw_block.tex_lod_scale_buildings" => "Distancia de texturas: edificios", "Interno", "Igual, para los edificios.";
    "raw_block.tex_lod_scale_objects" => "Distancia de texturas: objetos", "Interno", "Igual, para los objetos del escenario.";
    "raw_block.tex_lod_scale_hd" => "Distancia de texturas: modelos de cerca", "Interno", "Igual, para los modelos de alto detalle.";
    "raw_block.tex_lod_scale_orphan_hd" => "Distancia de texturas: modelos sueltos", "Interno", "Igual, para modelos detallados sin versión lejana propia.";
    "raw_block.tex_lod_scale_lod" => "Distancia de texturas: lejanos", "Interno", "Igual, para los modelos lejanos.";
    "raw_block.tex_lod_scale_slod1" => "Distancia de texturas: horizonte 1", "Interno", "Igual, para el primer escalón del horizonte.";
    "raw_block.tex_lod_scale_slod2" => "Distancia de texturas: horizonte 2", "Interno", "Igual, para el segundo escalón del horizonte.";
    "raw_block.tex_lod_scale_slod3" => "Distancia de texturas: horizonte 3", "Interno", "Igual, para el tercer escalón del horizonte.";
    "raw_block.tex_lod_scale_slod4" => "Distancia de texturas: horizonte 4", "Interno", "Igual, para el escalón más lejano.";
    "raw_block.small_cull_threshold" => "Objetos diminutos", "Interno", "Por debajo de este tamaño los objetos no se dibujan.";
    "raw_block.max_tex_upgrades_per_frame" => "Texturas cargadas por cuadro", "Interno", "Cuántas texturas puede mejorar el juego en cada cuadro.";
    "raw_block.texture_streaming_quality" => "Carga de texturas", "Interno", "Calidad de la carga de texturas mientras te mueves.";
    "raw_block.lens_flares_screen_res_div_exponent" => "Reducción de destellos de lente", "Interno", "Cada paso dibuja los destellos a la mitad de resolución.";
    "raw_block.particle_lighting_quality" => "Luz sobre las partículas", "Interno", "Cómo se iluminan el humo y el polvo.";
    "raw_block.ped_max_texture_quality" => "Texturas de personas", "Interno", "Tope de calidad de las texturas de la gente.";
    "raw_block.ped_prop_max_texture_quality" => "Texturas de accesorios", "Interno", "Tope de calidad de gorras, bolsos y demás.";
    "raw_block.pom_quality" => "Relieve simulado", "Interno", "Profundidad aparente de muros y suelos sin añadir geometría.";
    "raw_block.rt_lod_light_shadows" => "Luces lejanas con rayos", "Interno", "Sombras de las luces lejanas con trazado de rayos.";
    "raw_block.rt_dynamic_shadows" => "Sombras móviles con rayos", "Interno", "Sombras de lo que se mueve con trazado de rayos.";
    "raw_block.shadow_alpha_shadow_quality" => "Sombras de superficies transparentes", "Interno", "Calidad de las sombras de vallas, cristales y hojas.";
    "raw_block.shadow_alpha_tinted_shadows" => "Sombras con color", "Interno", "Los cristales tintados proyectan sombra de su color.";
    "raw_block.shadow_grass_shadows" => "Sombras de la hierba", "Interno", "Calidad de las sombras de la hierba.";
    "raw_block.shadow_long_shadows" => "Sombras largas", "Interno", "Sombras largas al amanecer y al atardecer.";
    "raw_block.shadow_particle_shadows" => "Sombras de partículas", "Interno", "El humo y el polvo proyectan sombra.";
    "raw_block.ssro_sample_count" => "Muestras en pantalla", "Interno", "Muestras para reflejos y sombras de contacto sobre la imagen.";
    "raw_block.transfer_queues_enabled" => "Colas de copia", "Interno", "Deja al juego usar sus colas de transferencia.";
    "raw_block.tree_quality" => "Árboles", "Interno", "Calidad general de los árboles.";
    "raw_block.imposter_quality" => "Árboles y objetos lejanos planos", "Interno", "Calidad de los sustitutos planos de lo que está lejos.";
    "raw_block.vehicle_lod_bias" => "Detalle de vehículos", "Interno", "Adelanta o atrasa el cambio de modelo de los vehículos.";
    "raw_block.vehicle_max_texture_quality" => "Texturas de vehículos", "Interno", "Tope de calidad de las texturas de los vehículos.";
    "raw_block.vehicle_hd_count" => "Vehículos en alto detalle", "Interno", "Cuántos se ven con todo el detalle a la vez.";
    "raw_block.volumetrics_lighting_quality" => "Luz dentro de la niebla", "Interno", "Cómo se iluminan la niebla y el humo.";
    "raw_block.volumetrics_raymarch_quality" => "Muestreo de la niebla", "Interno", "Precisión del cálculo de los efectos con volumen.";
    "raw_block.volumetrics_raymarch_resolution_unclamped" => "Niebla a resolución completa", "Interno", "Calcula los efectos con volumen sin reducir resolución.";
    "raw_block.water_lighting_quality" => "Luz del agua", "Interno", "Cómo se ilumina el agua.";
    "raw_block.water_reflection_res_x" => "Reflejo del agua: ancho", "Interno", "Anchura de la imagen reflejada en el agua.";
    "raw_block.water_reflection_res_y" => "Reflejo del agua: alto", "Interno", "Altura de la imagen reflejada en el agua.";
    "raw_block.water_reflection_ssr" => "Reflejos en el agua", "Interno", "El agua refleja lo que hay en pantalla.";
    "raw_block.water_simulation_quality" => "Movimiento del agua", "Interno", "Calidad de la simulación del agua.";
    "raw_block.water_surface_wave_sim_quality" => "Olas", "Interno", "Calidad del oleaje de la superficie.";
    "raw_block.water_tessellation_quality" => "Relieve del agua", "Interno", "Geometría de la superficie del agua.";
    "raw_block.weapon_max_texture_quality" => "Texturas de armas", "Interno", "Tope de calidad de las texturas de las armas.";
    "raw_block.world_height_shadow_quality" => "Sombras del terreno lejano", "Interno", "Sombras de montañas y relieve a gran distancia.";
    "raw_block.vrs_enabled" => "Sombreado variable", "Interno", "Calcula menos donde apenas se nota.";
    "raw_block.map_msaa" => "Suavizado del mapa", "Interno", "Líneas del mapa sin dientes de sierra.";
    "raw_block.timecycle_quality" => "Efectos de la hora del día", "Interno", "Calidad de la luz y el cielo según la hora.";
    "raw_block.manual_mip_bias" => "Sesgo de texturas", "Interno", "Bajo 0, más nítidas; sobre 0, más borrosas.";
}
