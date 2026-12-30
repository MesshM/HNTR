// Cuándo se puede gastar gráfica: nunca con el juego en marcha ni con la ventana oculta.
const raiz = document.documentElement
const menos = matchMedia('(prefers-reduced-motion: reduce)')
const opaco = matchMedia('(prefers-reduced-transparency: reduce), (prefers-contrast: more)')
/** Un filtro SVG en backdrop-filter solo lo pinta Chromium. */
const chromium = /\bChrome\/\d/.test(navigator.userAgent)
let jugando = false

function aplicar(): void {
  const activos = !jugando && document.visibilityState !== 'hidden'
  raiz.dataset.efectos = activos ? 'on' : 'off'
  raiz.dataset.lente = activos && chromium && !opaco.matches ? 'on' : 'off'
}

export function ponerJugando(valor: boolean): void {
  if (jugando === valor && raiz.dataset.efectos) return
  jugando = valor
  aplicar()
}

/** Sin recorrido: todo salta a su sitio. */
export const quieto = () => raiz.dataset.efectos === 'off' || menos.matches

document.addEventListener('visibilitychange', aplicar)
opaco.addEventListener('change', aplicar)
aplicar()
