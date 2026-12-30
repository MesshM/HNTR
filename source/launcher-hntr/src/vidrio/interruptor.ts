// Interruptor estilo iOS: la perilla blanca se vuelve vidrio al tocarla y sigue al dedo.
import { quieto } from './entorno'

const RECORRIDO = 20

export function interruptor(marco: HTMLElement): void {
  const campo = marco.querySelector('input')!, pista = marco.querySelector<HTMLElement>('.switch-track')!
  if (pista.firstChild) return
  pista.innerHTML = '<span class="switch-on"></span><span class="switch-perilla"><span class="perilla-vidrio"></span><span class="perilla-blanca"></span></span>'
  let gesto: { x: number; desde: number; p: number | null } | null = null, ignorar = false, reloj = 0
  const vidrio = (activo: boolean) => { clearTimeout(reloj); activo ? marco.dataset.vivo = 'true' : delete marco.dataset.vivo }
  const soltar = () => { clearTimeout(reloj); if (quieto()) vidrio(false); else reloj = window.setTimeout(() => vidrio(false), 340) }
  const terminar = () => { gesto = null; delete marco.dataset.arrastre; marco.style.removeProperty('--p') }

  campo.addEventListener('change', () => { if (!quieto()) vidrio(true); soltar() })
  campo.addEventListener('pointerdown', e => {
    if (e.button !== 0 || campo.disabled) return
    gesto = { x: e.clientX, desde: campo.checked ? 1 : 0, p: null }
    campo.setPointerCapture(e.pointerId)
    vidrio(true)
  })
  campo.addEventListener('pointermove', e => {
    if (!gesto) return
    const dx = e.clientX - gesto.x
    if (gesto.p === null && Math.abs(dx) < 4) return
    gesto.p = Math.min(1, Math.max(0, gesto.desde + dx / RECORRIDO))
    marco.dataset.arrastre = 'true'
    marco.style.setProperty('--p', String(gesto.p))
  })
  campo.addEventListener('pointerup', () => {
    if (!gesto) return
    const p = gesto.p
    terminar()
    if (p !== null) {
      if (p >= .5 !== campo.checked) campo.click()
      // El clic que manda el navegador al soltar volvería a cambiarlo.
      ignorar = true
      window.setTimeout(() => { ignorar = false })
    }
    soltar()
  })
  campo.addEventListener('pointercancel', () => { terminar(); vidrio(false) })
  campo.addEventListener('click', e => { if (ignorar && e.isTrusted) { ignorar = false; e.preventDefault() } })
}
