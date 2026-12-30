// Control deslizante con perilla de vidrio. Manda el <input type="range"> real, transparente
// y encima: teclado y lectores de pantalla son los del navegador.
import { quieto } from './entorno'

export function deslizador(campo: HTMLInputElement): void {
  if (campo.parentElement!.classList.contains('vd')) return
  const caja = document.createElement('span')
  caja.className = 'vd'
  campo.before(caja)
  caja.append(campo)
  caja.insertAdjacentHTML('beforeend', `<span class="vd-pinta" aria-hidden="true"><span class="vd-pista"><span class="vd-llena"></span></span><span class="vd-carril"><span class="vd-perilla"><span class="perilla-vidrio"></span><span class="perilla-blanca"></span></span></span></span>`)
  const lugar = () => {
    const min = Number(campo.min), max = Number(campo.max)
    caja.style.setProperty('--p', String(max > min ? (Number(campo.value) - min) / (max - min) : 0))
  }
  lugar()
  campo.addEventListener('input', lugar)

  // Se estira con la velocidad y cede un poco pasado un extremo.
  let ultimo: { x: number; t: number } | null = null, reloj = 0
  const poner = (v: string, n: string) => caja.style.setProperty(v, n)
  const soltar = () => { ultimo = null; delete caja.dataset.vivo; poner('--e', '0'); poner('--fuera', '0px') }
  campo.addEventListener('pointerdown', e => {
    if (e.button !== 0 || campo.disabled) return
    ultimo = { x: e.clientX, t: e.timeStamp }
    caja.dataset.vivo = 'true'
  })
  campo.addEventListener('pointermove', e => {
    if (!ultimo || quieto() || e.timeStamp <= ultimo.t) return
    poner('--e', String(Math.min(1, Math.abs(e.clientX - ultimo.x) / (e.timeStamp - ultimo.t) / 1.4)))
    ultimo = { x: e.clientX, t: e.timeStamp }
    const r = caja.getBoundingClientRect()
    const pasado = Math.min(0, e.clientX - r.left) + Math.max(0, e.clientX - r.right)
    poner('--fuera', `${Math.sign(pasado) * 7 * (1 - Math.exp(-Math.abs(pasado) / 60))}px`)
    clearTimeout(reloj)
    reloj = window.setTimeout(() => poner('--e', '0'), 90)
  })
  for (const fin of ['pointerup', 'pointercancel', 'lostpointercapture', 'blur']) campo.addEventListener(fin, soltar)
}
