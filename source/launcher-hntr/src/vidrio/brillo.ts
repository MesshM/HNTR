// El brillo especular que sigue al ratón por los paneles de vidrio. La capa va detrás del texto.
import { quieto } from './entorno'

const PANELES = '.vidrio, .losa, .listo, .grupo, .card, .flat-rows, .preajuste, .home-facts > div, .runtime-row'
let actual: HTMLElement | null = null
let pedido = 0

export function seguirBrillo(): void {
  document.addEventListener('pointermove', e => {
    if (pedido || quieto() || e.pointerType === 'touch') return
    pedido = requestAnimationFrame(() => {
      pedido = 0
      const panel = (e.target as Element).closest<HTMLElement>(PANELES)
      if (actual && actual !== panel) actual.classList.remove('iluminado')
      actual = panel
      if (!panel) return
      let capa = panel.querySelector<HTMLElement>(':scope > .brillo')
      if (!capa) {
        capa = document.createElement('i')
        capa.className = 'brillo'
        capa.setAttribute('aria-hidden', 'true')
        capa.append(document.createElement('i'))
        panel.append(capa)
      }
      const caja = panel.getBoundingClientRect()
      ;(capa.firstElementChild as HTMLElement).style.transform = `translate(${e.clientX - caja.left}px, ${e.clientY - caja.top}px)`
      panel.classList.add('iluminado')
    })
  }, { passive: true })
  document.documentElement.addEventListener('pointerleave', () => actual?.classList.remove('iluminado'))
}
