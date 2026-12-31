// Palabras de los valores. Nombres y leyendas de cada opción: src-tauri/src/textos.rs.
const palabras: Record<string, string> = {
  default: 'Del juego', off: 'No', on: 'Sí', auto: 'Automático', low: 'Bajo', medium: 'Medio', high: 'Alto', ultra: 'Ultra',
  native: 'Nativo', 'ultra-quality': 'Ultra calidad', quality: 'Calidad', balanced: 'Equilibrado', perf: 'Rendimiento',
  'ultra-perf': 'Ultra rendimiento', fsr: 'FSR', xess: 'XeSS', dittosr: 'DittoSR', mvfg: 'MVFG', real: 'Real', projection: 'Proyección',
  borderless: 'Sin bordes', fullscreen: 'Completa', windowed: 'Ventana', manual: 'Manual', auto_vrr: 'VRR automático',
  match_monitor: 'La del monitor', custom: 'Personalizado', ps5_pro: 'PS5 Pro', series_x: 'Series X', series_s: 'Series S',
  'series-x': 'Series X', 'series-s': 'Series S', low_spec_8gb: '8 GB de vídeo', high_end_pc: 'PC potente', pc_quality: 'PC Calidad', 'low-end': 'PC modesto',
  performance: 'Rendimiento', restore: 'Restaurar', vanilla: 'Original', renodrt: 'RenoDRT', renodx: 'RenoDX', psychov: 'PsychoV',
  xbox: 'Xbox', playstation: 'PlayStation', steam: 'Steam', keys: 'Teclas', classic: 'Clásico', vodka: 'VODKA', modern: 'Moderno',
  square_dpad_down: 'Cuadrado + abajo', stick_clicks: 'L3 + R3', steam_grip: 'Agarre de Steam', 'top-left': 'Arriba izquierda',
  'top-center': 'Arriba centro', 'top-right': 'Arriba derecha', 'bottom-left': 'Abajo izquierda', 'bottom-right': 'Abajo derecha',
  all: 'Sí', full: 'Completa', smart: 'Inteligente', essential: 'Esencial', fast: 'Rápida', max: 'Máximo', frame_warp: 'Frame Warp', original: 'Original',
  dx12: 'DirectX 12', vulkan: 'Vulkan',
}

export function opcion(clave: string, valor: string): string {
  if (clave === 'perf_overlay') return { off: 'No', mini: 'Simple', medium: 'Completo' }[valor] ?? valor
  if (clave === 'rt_quality' && valor === 'custom') return 'Personalizada'
  if (clave === 'traffic_density' || clave === 'crowd_density') return valor + ' %'
  if (clave === 'tree_distance') return valor === '1x' ? 'Original' : '×' + valor.replace('x', '').replace('.', ',')
  if (clave === 'view_distance') return valor === '1' ? 'Del juego (×1)' : '×' + valor.replace('.', ',')
  if (clave === 'sharpening') return `${Math.round(Number(valor) * 100)} %`
  if (clave === 'fg_multiplier') return valor.replace(/^(\d+)x$/, '×$1')
  return palabras[valor] ?? valor.replace(/^(\d+)x(\d+)$/, '$1 × $2').replace(/_/g, ' ')
}

export const secciones: [string, string, string][] = [
  ['pantalla', 'Pantalla', 'Dónde y cómo se ve el juego.'],
  ['graficos', 'Gráficos', 'Elige un preajuste y retoca lo que quieras.'],
  ['escalado', 'Escalado y fotogramas', 'Más fluidez sin bajar la resolución de tu pantalla.'],
  ['rayos', 'Iluminación y rayos', 'Luz, reflejos y sombras. Es lo que más pide a la gráfica.'],
  ['latencia', 'Latencia', 'Que el juego responda antes a tus manos.'],
  ['interfaz', 'Interfaz', 'Contador, menú del juego y avisos.'],
  ['controles', 'Controles', 'Teclado, ratón y mando.'],
  ['contenido', 'Contenido y arranque', 'Qué se carga y cómo empieza.'],
  ['avanzado', 'Avanzado', 'Para expertos. «Del juego» no cambia nada.'],
]

/** Apartados que empiezan cerrados. */
export const plegados = new Set(['DualSense', 'Ajustes internos del juego'])

/** Los preajustes de `meta.profile`: [valor, nombre, qué trae]. Ninguno promete FPS. */
export const preajustes: [string, string, string][] = [
  ['series_x', 'Consola', 'Series X. FSR Calidad con ×2.'],
  ['pc_quality', 'PC Calidad', 'La mejor imagen que aguanta una RX 9060 XT: sombras cercanas, FSR Calidad y ×2.'],
  ['ps5_pro', 'PS5 Pro', 'FSR Equilibrado, ×2 y reflejos nítidos.'],
  ['series_s', 'Series S', 'Más ligero: FSR Equilibrado con ×2.'],
  ['low_spec_8gb', 'Tarjeta de 8 GB', 'Cuida la memoria de vídeo.'],
  ['high_end_pc', 'Máxima calidad', 'Casi todo en Ultra. Sin medir: puede bajar de 35 FPS.'],
  ['custom', 'Personalizado', 'Tus ajustes, sin preajuste.'],
]
