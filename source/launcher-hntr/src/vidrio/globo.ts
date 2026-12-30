// Globos de ayuda: todo `title` se muestra en una píldora de vidrio, con ratón o con teclado.
import { animar } from './muelle'

export function globos(): void {
  const globo = document.createElement('div')
  globo.className = 'globo'
  globo.id = 'globo'
  globo.popover = 'manual'
  globo.setAttribute('role', 'tooltip')
  document.body.append(globo)
  let reloj = 0, ancla: HTMLElement | null = null

  const ocultar = () => {
    clearTimeout(reloj)
    ancla?.removeAttribute('aria-describedby')
    ancla = null
    if (globo.matches(':popover-open')) globo.hidePopover()
  }
  const mostrar = (nodo: HTMLElement, espera: number) => {
    if (nodo === ancla) return
    ocultar()
    // El globo del sistema saldría encima: el texto se guarda aparte.
    if (nodo.title) { nodo.dataset.globo = nodo.title; nodo.removeAttribute('title') }
    ancla = nodo
    reloj = window.setTimeout(() => {
      if (!nodo.isConnected) return
      globo.textContent = nodo.dataset.globo!
      // Los diálogos viven en la capa superior: al reabrirse el globo queda encima.
      globo.showPopover()
      nodo.setAttribute('aria-describedby', 'globo')
      const r = nodo.getBoundingClientRect()
      const encima = r.top - globo.offsetHeight - 8 > 4
      globo.style.left = Math.max(6, Math.min(r.left + r.width / 2 - globo.offsetWidth / 2, innerWidth - globo.offsetWidth - 6)) + 'px'
      globo.style.top = (encima ? r.top - globo.offsetHeight - 8 : r.bottom + 8) + 'px'
      animar(globo, [{ opacity: 0, transform: `translateY(${encima ? 4 : -4}px) scale(.96)` }, { opacity: 1, transform: 'none' }])
    }, espera)
  }
  const de = (e: Event) => (e.target as Element).closest?.<HTMLElement>('[title], [data-globo]') ?? null
  document.addEventListener('pointerover', e => { const n = de(e); n ? mostrar(n, 350) : ocultar() })
  document.addEventListener('focusin', e => { const n = de(e); if (n?.matches(':focus-visible')) mostrar(n, 0) })
  document.addEventListener('focusout', ocultar)
  document.addEventListener('pointerdown', ocultar, true)
  document.addEventListener('scroll', ocultar, true)
  document.addEventListener('keydown', e => { if (e.key === 'Escape') ocultar() })
}
