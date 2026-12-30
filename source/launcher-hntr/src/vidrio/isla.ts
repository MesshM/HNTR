// El aviso como isla: entra como un círculo con su icono y se abre hasta ser la tarjeta.
import { icons } from '../icons'
import { animar, SUAVE, VIVO } from './muelle'

const CIRCULO = 46
let salida: Animation | undefined

export function pintarIsla(caja: HTMLElement, texto: string, error: boolean): void {
  salida?.cancel()
  salida = undefined
  if (!texto) {
    if (caja.hidden) return
    salida = animar(caja, [{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'translateX(40px) scale(.9)' }], SUAVE, { duration: 220, easing: 'ease-in', fill: 'forwards' })
    if (!salida) { caja.hidden = true; return }
    salida.onfinish = () => { caja.hidden = true; salida?.cancel(); salida = undefined }
    return
  }
  const nuevo = caja.hidden
  caja.hidden = false
  caja.className = 'notice' + (error ? ' error' : '')
  caja.setAttribute('role', error ? 'alert' : 'status')
  caja.innerHTML = `<span class="notice-icono" aria-hidden="true">${error ? icons.warn : icons.check}</span><div class="notice-body"></div>
    <button type="button" class="notice-close" data-accion="cerrar-aviso" aria-label="Cerrar aviso">${icons.close}</button>`
  caja.querySelector('.notice-body')!.textContent = texto
  if (!nuevo) return
  const { offsetWidth: w, offsetHeight: h } = caja
  animar(caja, [{ transform: `translateX(24px) scale(${CIRCULO / w}, ${Math.min(1, CIRCULO / h)})`, opacity: 0 }, { transform: 'none', opacity: 1 }], VIVO)
  for (const hijo of caja.children) animar(hijo, [{ opacity: 0 }, { opacity: 1 }], SUAVE, { delay: 180 })
}
