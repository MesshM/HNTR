// La cápsula que se desliza entre las opciones de un grupo. Cada borde es un resorte:
// el de delante rígido y el de atrás blando, así se estira hacia donde va. Encima del
// texto lleva la lente, que solo dobla en el canto. Solo anima transform y opacity.
import { quieto } from './entorno'
import { mapas } from './lente'
import { paso, type Punto, type Resorte } from './muelle'

const DELANTE: Resorte = { k: 520, z: .72 }
const DETRAS: Resorte = { k: 240, z: .8 }
const PRESION: Resorte = { k: 300, z: .5 }
const LADOS = ['l', 'r', 't', 'b'] as const
const ELEGIDO = '[aria-selected="true"], [aria-checked="true"], [data-activa="true"]'
const SVG = 'http://www.w3.org/2000/svg'
let serie = 0

export function capsula(grupo: HTMLElement, selector: string): void {
  if (grupo.classList.contains('con-capsula')) return
  grupo.classList.add('con-capsula')
  const nueva = (clase: string) => { const s = document.createElement('span'); s.className = clase; s.setAttribute('aria-hidden', 'true'); return s }
  const base = nueva('cap cap-base'), lente = nueva('cap cap-lente')
  const id = 'lente-' + ++serie
  const svg = document.createElementNS(SVG, 'svg')
  svg.setAttribute('class', 'cap-filtro')
  svg.setAttribute('aria-hidden', 'true')
  svg.innerHTML = `<filter id="${id}" x="0" y="0" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
    <feImage x="0" y="0" preserveAspectRatio="none" result="mapa"/><feDisplacementMap in="SourceGraphic" in2="mapa" xChannelSelector="R" yChannelSelector="G"/></filter>`
  const filtro = svg.firstElementChild!, imagen = filtro.firstElementChild!, mueve = filtro.lastElementChild!
  lente.style.setProperty('--lente', `url(#${id})`)
  grupo.prepend(base)
  grupo.append(lente, svg)

  const bordes: Record<(typeof LADOS)[number], Punto & { resorte: Resorte }> = {
    l: { p: 0, v: 0, resorte: DELANTE }, r: { p: 0, v: 0, resorte: DELANTE }, t: { p: 0, v: 0, resorte: DELANTE }, b: { p: 0, v: 0, resorte: DELANTE },
  }
  const presion = { p: 0, v: 0 }
  let pulsada = 0, materia = 0, sobre: HTMLElement | null = null, cuadro = 0, antes = 0
  let destino: { x: number; y: number; w: number; h: number } | null = null
  let tam = { w: 0, h: 0 }

  const pintar = () => {
    if (!tam.w) return
    const { l, r, t, b } = bordes
    const ex = Math.min(1.7, Math.max(2, r.p - l.p) / tam.w), ey = Math.min(1.7, Math.max(2, b.p - t.p) / tam.h)
    const crece = .94 + .06 * materia
    const w = Math.max(1, (tam.w * ex / (ey > 1 ? 1 + (ey - 1) * .3 : 1) + presion.p * 6) * crece)
    const h = Math.max(1, (tam.h * ey / (ex > 1 ? 1 + (ex - 1) * .3 : 1) + presion.p * 6) * crece)
    const transform = `translate(${(l.p + r.p - w) / 2}px, ${(t.p + b.p - h) / 2}px) scale(${w / tam.w}, ${h / tam.h})`
    for (const capa of [base, lente]) {
      capa.style.transform = transform
      capa.style.opacity = String(materia)
      // Apagada no se pinta: la lente no cuesta gráfica.
      capa.style.visibility = materia ? '' : 'hidden'
    }
    // Quieta apenas dobla, para que el texto se lea; en marcha o pulsada, como una lupa.
    const prisa = Math.min(1, Math.abs(l.v + r.v + t.v + b.v) / 800)
    mueve.setAttribute('scale', String(Math.round(materia * (6 + 14 * Math.max(prisa, presion.p)))))
  }

  const tic = (ahora: number) => {
    const dt = Math.min(.05, (ahora - antes) / 1000 || 1 / 60)
    antes = ahora
    const objetivo = destino && { l: destino.x, r: destino.x + destino.w, t: destino.y, b: destino.y + destino.h }
    const pasos = Math.ceil(dt * 240)
    for (let i = 0; i < pasos; i++) {
      if (objetivo) for (const lado of LADOS) paso(bordes[lado].resorte, bordes[lado], objetivo[lado], dt / pasos)
      paso(PRESION, presion, pulsada, dt / pasos)
    }
    materia = destino ? Math.min(1, materia + dt / .26) : Math.max(0, materia - dt / .18)
    const quietos = materia === (destino ? 1 : 0) && Math.abs(presion.p - pulsada) < .002 && Math.abs(presion.v) < .01
      && (!objetivo || LADOS.every(s => Math.abs(bordes[s].p - objetivo[s]) < .1 && Math.abs(bordes[s].v) < 1))
    pintar()
    cuadro = quietos ? 0 : requestAnimationFrame(tic)
  }

  const colocar = () => {
    if (!destino) return
    const { x, y, w, h } = destino
    Object.assign(bordes.l, { p: x, v: 0 }); Object.assign(bordes.r, { p: x + w, v: 0 })
    Object.assign(bordes.t, { p: y, v: 0 }); Object.assign(bordes.b, { p: y + h, v: 0 })
  }

  const ir = (salta = false) => {
    const elemento = (sobre?.isConnected ? sobre : null) ?? grupo.querySelector<HTMLElement>(`:is(${selector}):is(${ELEGIDO})`)
    if (!elemento?.offsetWidth) destino = null
    else {
      const nuevo = { x: elemento.offsetLeft, y: elemento.offsetTop, w: elemento.offsetWidth, h: elemento.offsetHeight }
      const aparece = !destino || materia === 0
      if (destino) {
        const derecha = nuevo.x > destino.x, abajo = nuevo.y > destino.y
        bordes.l.resorte = derecha ? DETRAS : DELANTE; bordes.r.resorte = derecha ? DELANTE : DETRAS
        bordes.t.resorte = abajo ? DETRAS : DELANTE; bordes.b.resorte = abajo ? DELANTE : DETRAS
      }
      destino = nuevo
      if (tam.w !== nuevo.w || tam.h !== nuevo.h) {
        tam = { w: nuevo.w, h: nuevo.h }
        const radio = parseFloat(getComputedStyle(elemento).borderTopLeftRadius) || nuevo.h / 2
        const m = mapas(tam.w, tam.h, radio)
        for (const capa of [base, lente]) Object.assign(capa.style, { width: tam.w + 'px', height: tam.h + 'px', borderRadius: Math.min(radio, tam.h / 2) + 'px' })
        lente.style.maskImage = `url(${m.mascara})`
        for (const nodo of [filtro, imagen]) { nodo.setAttribute('width', String(tam.w)); nodo.setAttribute('height', String(tam.h)) }
        imagen.setAttribute('href', m.desplazamiento)
      }
      if (aparece || salta) colocar()
    }
    if (quieto()) {
      cancelAnimationFrame(cuadro); cuadro = 0
      colocar(); presion.p = 0; materia = destino ? 1 : 0
      pintar()
    } else if (!cuadro) { antes = performance.now(); cuadro = requestAnimationFrame(tic) }
  }

  const opcion = (e: Event) => (e.target as Element).closest<HTMLElement>(selector)
  grupo.addEventListener('pointerover', e => { const o = opcion(e); if (o && !(o as HTMLButtonElement).disabled) { sobre = o; ir() } })
  grupo.addEventListener('pointerleave', () => { sobre = null; pulsada = 0; ir() })
  grupo.addEventListener('focusin', e => { const o = opcion(e); if (o?.matches(':focus-visible')) { sobre = o; ir() } })
  grupo.addEventListener('focusout', () => { sobre = null; ir() })
  grupo.addEventListener('pointerdown', e => { if (opcion(e)) { pulsada = 1; ir() } })
  for (const fin of ['pointerup', 'pointercancel']) grupo.addEventListener(fin, () => { pulsada = 0; ir() })
  new MutationObserver(() => ir()).observe(grupo, { subtree: true, attributeFilter: ['aria-selected', 'aria-checked', 'data-activa'] })
  // Al cambiar el tamaño (o al hacerse visible) se recoloca sin viajar.
  new ResizeObserver(() => ir(true)).observe(grupo)
}
