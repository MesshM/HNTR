// Palabras de los valores. Nombres y leyendas de cada opción: src-tauri/src/textos.rs.
const palabras: Record<string, string> = {
  default: 'Del juego', off: 'No', on: 'Sí', auto: 'Automático', low: 'Bajo', medium: 'Medio', high: 'Alto', ultra: 'Ultra',
  native: 'Nativo', 'ultra-quality': 'Ultra calidad', quality: 'Calidad', balanced: 'Equilibrado', perf: 'Rendimiento',
  'ultra-perf': 'Ultra rendimiento', fsr: 'FSR', xess: 'XeSS', dittosr: 'DittoSR', mvfg: 'MVFG', real: 'Real', projection: 'Proyección',
  borderless: 'Sin bordes', fullscreen: 'Completa', windowed: 'Ventana', manual: 'Manual', auto_vrr: 'VRR automático',
  match_monitor: 'La del monitor', custom: 'Personalizado', ps5_pro: 'PS5 Pro', series_x: 'Series X', series_s: 'Series S',
  'series-x': 'Series X', 'series-s': 'Series S', low_spec_8gb: '8 GB de vídeo', high_end_pc: 'PC potente', 'low-end': 'PC modesto',
  performance: 'Rendimiento', restore: 'Restaurar', vanilla: 'Original', renodrt: 'RenoDRT', renodx: 'RenoDX', psychov: 'PsychoV',
  xbox: 'Xbox', playstation: 'PlayStation', steam: 'Steam', keys: 'Teclas', classic: 'Clásico', vodka: 'VODKA', modern: 'Moderno',
  square_dpad_down: 'Cuadrado + abajo', stick_clicks: 'L3 + R3', steam_grip: 'Agarre de Steam', 'top-left': 'Arriba izquierda',
  'top-center': 'Arriba centro', 'top-right': 'Arriba derecha', 'bottom-left': 'Abajo izquierda', 'bottom-right': 'Abajo derecha',
  all: 'Sí', full: 'Completa', smart: 'Inteligente', essential: 'Esencial', fast: 'Rápida', max: 'Máximo', frame_warp: 'Frame Warp',
}

export function opcion(clave: string, valor: string): string {
  if (clave === 'perf_overlay') return { off: 'No', mini: 'Simple', medium: 'Completo' }[valor] ?? valor
  if (clave === 'view_distance') return valor === '1' ? 'Del juego (×1)' : '×' + valor.replace('.', ',')
  if (clave === 'sharpening') return `${Math.round(Number(valor) * 100)} %`
  if (clave === 'fg_multiplier' && valor === '3x') return '×3 (experimental)'
  if (clave === 'fg_multiplier') return valor.replace(/^(\d+)x$/, '×$1')
  return palabras[valor] ?? valor.replace(/^(\d+)x(\d+)$/, '$1 × $2').replace(/_/g, ' ')
}

export const grupos: [string, string, string][] = [
  ['graficos', 'Gráficos', ''], ['pantalla', 'Pantalla', ''], ['controles', 'Controles', ''], ['contador', 'Contador y menú', ''],
  ['arranque', 'Arranque', ''], ['experimental', 'Experimental', 'En pruebas: pueden bajar los FPS o dar fallos.'],
  ['avanzado', 'Avanzado', 'Valores internos del juego. «Del juego» deja el del perfil base.'],
]
