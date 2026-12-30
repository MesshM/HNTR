// La ventana nace del botón que la abrió y vuelve a él al cerrarse.
import { animar, SUAVE, VIVO } from './muelle'

let origen: DOMRect | null = null
document.addEventListener('pointerdown', e => { origen = (e.target as Element).closest('button')?.getBoundingClientRect() ?? null }, true)
document.addEventListener('keydown', e => { if (e.key === 'Enter' || e.key === ' ') origen = (e.target as Element).closest?.('button')?.getBoundingClientRect() ?? origen }, true)

/** El transform que pone la caja encima del botón de origen. */
function desde(caja: HTMLElement, o: DOMRect | null): string {
  if (!o) return 'scale(.92)'
  const r = caja.getBoundingClientRect()
  return `translate(${o.left + o.width / 2 - r.left - r.width / 2}px, ${o.top + o.height / 2 - r.top - r.height / 2}px) scale(${o.width / r.width}, ${o.height / r.height})`
}

const origenes = new WeakMap<HTMLDialogElement, DOMRect | null>()

export function abrirDialogo(caja: HTMLDialogElement): void {
  origenes.set(caja, origen)
  caja.returnValue = ''
  caja.showModal()
  animar(caja, [{ transform: desde(caja, origen), opacity: 0 }, { transform: 'none', opacity: 1 }], VIVO)
}

export function cerrarDialogo(caja: HTMLDialogElement, valor = ''): void {
  if (!caja.open || caja.dataset.cerrando) return
  const salida = animar(caja, [{ transform: 'none', opacity: 1 }, { transform: desde(caja, origenes.get(caja) ?? null), opacity: 0 }], SUAVE, { duration: 200, easing: 'ease-in', fill: 'forwards' })
  if (!salida) return caja.close(valor)
  caja.dataset.cerrando = 'si'
  const fin = () => { delete caja.dataset.cerrando; caja.close(valor); salida.cancel() }
  salida.onfinish = fin
}
