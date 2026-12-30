// El vidrio del lanzador. `iniciarVidrio` una vez; `vestir` después de cada redibujado.
import '../estilos/vidrio/superficie.css'
import '../estilos/vidrio/capsula.css'
import '../estilos/vidrio/controles.css'
import '../estilos/vidrio/flotantes.css'
import '../estilos/vidrio/movimiento.css'
import { seguirBrillo } from './brillo'
import { buscador } from './buscador'
import { capsula } from './capsula'
import { cerrarDesplegables, desplegable } from './desplegable'
import { deslizador } from './deslizador'
import { globos } from './globo'
import { interruptor } from './interruptor'
import { flechas, repartirTabulador } from './teclado'

export { abrirDialogo, cerrarDialogo } from './dialogo'
export { ponerJugando } from './entorno'
export { pintarIsla } from './isla'
export { animar, SUAVE, VIVO } from './muelle'
export { cerrarDesplegables }

export function iniciarVidrio(): void {
  seguirBrillo()
  globos()
  flechas()
}

/** Convierte lo recién dibujado. Es idempotente. */
export function vestir(raiz: HTMLElement): void {
  const todos = <T extends Element>(s: string) => [...raiz.querySelectorAll<T>(s)]
  todos<HTMLSelectElement>('select.select-native').forEach(desplegable)
  todos<HTMLInputElement>('input.slider-input').forEach(deslizador)
  todos<HTMLElement>('.switch').forEach(interruptor)
  todos<HTMLInputElement>('input[type="search"]').forEach(buscador)
  todos<HTMLElement>('.nav').forEach(g => capsula(g, '.nv'))
  todos<HTMLElement>('.secciones').forEach(g => capsula(g, '.seccion-btn'))
  todos<HTMLElement>('.segmented').forEach(g => capsula(g, '.seg-btn'))
  todos<HTMLElement>('[role="tablist"], [role="radiogroup"], .preajustes').forEach(repartirTabulador)
}
