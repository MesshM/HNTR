// Desplegable de vidrio. El <select> sigue siendo el que tiene el valor y lanza `change`;
// esto pone la píldora y la lista, con teclado completo. La lista nace de la píldora.
import { capsula } from './capsula'
import { animar, VIVO } from './muelle'
import { icons } from '../icons'

let cerrarAbierta: (() => void) | null = null

export function desplegable(select: HTMLSelectElement): void {
  const marco = select.parentElement!
  if (marco.querySelector('.desp')) return
  const nombre = select.getAttribute('aria-label') ?? ''
  const boton = document.createElement('button')
  boton.type = 'button'
  boton.className = 'desp'
  // El id pasa a la píldora: es la que recibe el foco y la etiqueta.
  boton.id = select.id
  select.removeAttribute('id')
  boton.disabled = select.disabled
  boton.setAttribute('role', 'combobox')
  boton.setAttribute('aria-haspopup', 'listbox')
  boton.setAttribute('aria-expanded', 'false')
  const elegido = select.selectedOptions[0]?.textContent ?? ''
  boton.setAttribute('aria-label', `${nombre}: ${elegido}`)
  boton.innerHTML = '<span></span>' + icons.chevron
  boton.firstElementChild!.textContent = elegido
  select.tabIndex = -1
  select.setAttribute('aria-hidden', 'true')
  marco.append(boton)
  marco.querySelector('.select-chevron')?.remove()

  const abrir = () => {
    cerrarAbierta?.()
    const lista = document.createElement('div')
    lista.className = 'desp-lista'
    lista.popover = 'manual'
    lista.id = boton.id + '-lista'
    lista.setAttribute('role', 'listbox')
    lista.setAttribute('aria-label', nombre)
    for (const o of select.options) {
      const fila = document.createElement('button')
      fila.type = 'button'
      fila.className = 'desp-opcion'
      fila.tabIndex = -1
      fila.dataset.valor = o.value
      fila.setAttribute('role', 'option')
      fila.setAttribute('aria-selected', String(o.selected))
      fila.textContent = o.textContent
      lista.append(fila)
    }
    document.body.append(lista)
    lista.showPopover()
    const r = boton.getBoundingClientRect()
    const ancho = Math.max(r.width, lista.offsetWidth)
    const abajo = innerHeight - r.bottom - 14, arriba = r.top - 14
    const haciaAbajo = abajo >= Math.min(lista.scrollHeight, 260) || abajo >= arriba
    lista.style.width = ancho + 'px'
    lista.style.maxHeight = Math.min(320, haciaAbajo ? abajo : arriba) + 'px'
    lista.style.left = Math.max(8, Math.min(r.right - ancho, innerWidth - ancho - 8)) + 'px'
    lista.style.top = (haciaAbajo ? r.bottom + 6 : r.top - 6 - lista.offsetHeight) + 'px'
    lista.style.transformOrigin = haciaAbajo ? 'top right' : 'bottom right'
    boton.setAttribute('aria-expanded', 'true')
    boton.setAttribute('aria-controls', lista.id)
    capsula(lista, '.desp-opcion')
    animar(lista, [{ transform: `scale(${r.width / ancho}, ${r.height / lista.offsetHeight})`, opacity: 0 }, { transform: 'none', opacity: 1 }], VIVO)
    const opciones = [...lista.querySelectorAll<HTMLElement>('.desp-opcion')]
    const actual = opciones.find(o => o.getAttribute('aria-selected') === 'true') ?? opciones[0]
    actual?.focus()
    actual?.scrollIntoView({ block: 'nearest' })

    let escrito = '', reloj = 0
    const cerrar = (foco = false) => {
      cerrarAbierta = null
      document.removeEventListener('pointerdown', fuera, true)
      document.removeEventListener('scroll', desplazado, true)
      window.removeEventListener('resize', alCambiar)
      boton.setAttribute('aria-expanded', 'false')
      boton.removeAttribute('aria-controls')
      lista.inert = true
      const salida = animar(lista, [{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'scale(.94)' }], VIVO, { duration: 120, easing: 'ease-in', fill: 'forwards' })
      salida ? salida.onfinish = () => lista.remove() : lista.remove()
      if (foco && boton.isConnected) boton.focus({ preventScroll: true })
    }
    const fuera = (e: Event) => { if (!lista.contains(e.target as Node) && !boton.contains(e.target as Node)) cerrar() }
    // Solo si se mueve algo que lleva la píldora consigo.
    const desplazado = (e: Event) => { if (!lista.contains(e.target as Node) && (e.target as Node).contains(boton)) cerrar() }
    const alCambiar = () => cerrar()
    const elegir = (fila: HTMLElement) => {
      const nuevo = fila.dataset.valor!
      cerrar(true)
      if (nuevo === select.value) return
      select.value = nuevo
      const texto = select.selectedOptions[0]?.textContent ?? ''
      boton.firstElementChild!.textContent = texto
      boton.setAttribute('aria-label', `${nombre}: ${texto}`)
      select.dispatchEvent(new Event('change', { bubbles: true }))
    }
    lista.addEventListener('click', e => { const f = (e.target as Element).closest<HTMLElement>('.desp-opcion'); if (f) elegir(f) })
    lista.addEventListener('keydown', e => {
      const i = opciones.indexOf(document.activeElement as HTMLElement)
      let a: number | undefined
      if (e.key === 'ArrowDown') a = Math.min(opciones.length - 1, i + 1)
      else if (e.key === 'ArrowUp') a = Math.max(0, i - 1)
      else if (e.key === 'Home') a = 0
      else if (e.key === 'End') a = opciones.length - 1
      else if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); return cerrar(true) }
      else if (e.key.length === 1 && e.key !== ' ') {
        clearTimeout(reloj)
        escrito += e.key.toLowerCase()
        reloj = window.setTimeout(() => { escrito = '' }, 600)
        a = opciones.findIndex(o => o.textContent!.toLowerCase().startsWith(escrito))
      } else return
      e.preventDefault()
      opciones[a!]?.focus()
      opciones[a!]?.scrollIntoView({ block: 'nearest' })
    })
    document.addEventListener('pointerdown', fuera, true)
    document.addEventListener('scroll', desplazado, true)
    window.addEventListener('resize', alCambiar)
    cerrarAbierta = () => cerrar()
  }

  boton.addEventListener('click', () => boton.getAttribute('aria-expanded') === 'true' ? cerrarAbierta?.() : abrir())
  boton.addEventListener('keydown', e => { if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); abrir() } })
}

/** Antes de redibujar o cambiar de página: no puede quedar una lista huérfana. */
export const cerrarDesplegables = () => cerrarAbierta?.()
