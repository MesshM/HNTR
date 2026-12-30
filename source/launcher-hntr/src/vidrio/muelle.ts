import { quieto } from './entorno'

/** Rigidez (k) y amortiguación relativa (z: 1 no rebota). */
export interface Resorte { k: number; z: number }
export interface Punto { p: number; v: number }

export function paso({ k, z }: Resorte, estado: Punto, objetivo: number, dt: number): void {
  estado.v += (-k * (estado.p - objetivo) - 2 * z * Math.sqrt(k) * estado.v) * dt
  estado.p += estado.v * dt
}

/** El mismo resorte como curva `linear()`, para la Web Animations API. */
function curva(resorte: Resorte): { easing: string; duration: number } {
  const estado = { p: 0, v: 0 }, puntos = [0]
  const dt = 1 / 240
  let n = 0
  while (n < 480 && (Math.abs(1 - estado.p) > .002 || Math.abs(estado.v) > .02)) {
    paso(resorte, estado, 1, dt)
    if (++n % 6 === 0) puntos.push(Math.round(estado.p * 1000) / 1000)
  }
  puntos.push(1)
  return { easing: `linear(${puntos.join(',')})`, duration: Math.round(n * dt * 1000) }
}

export const SUAVE = curva({ k: 320, z: .86 })
export const VIVO = curva({ k: 420, z: .68 })

/** Anima con resorte (solo transform y opacity); sin efectos no hace nada. */
export function animar(nodo: Element, cuadros: Keyframe[], resorte = SUAVE, extra: KeyframeAnimationOptions = {}): Animation | undefined {
  if (quieto()) return undefined
  return nodo.animate(cuadros, { ...resorte, fill: 'backwards', ...extra })
}
