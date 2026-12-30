// Óptica de la lente: un bisel de perfil «squircle» que refracta según la ley de Snell
// (aire 1, vidrio 1,5). Se calculan dos mapas por tamaño y se guardan.
const IOR = 1.5
const MUESTRAS = 128
const GROSOR = .5

const altura = (x: number) => Math.pow(1 - Math.pow(1 - Math.min(1, Math.max(0, x)), 4), .25)

const perfil = (() => {
  const crudo = Array.from({ length: MUESTRAS }, (_, i) => {
    const x = i / (MUESTRAS - 1)
    const incidencia = Math.atan((altura(x + .001) - altura(x - .001)) / .002)
    return (altura(x) + GROSOR) * Math.tan(incidencia - Math.asin(Math.sin(incidencia) / IOR))
  })
  const maximo = Math.max(...crudo) || 1
  return crudo.map(v => v / maximo)
})()

export interface Mapas { desplazamiento: string; mascara: string }
const cache = new Map<string, Mapas>()

/** Mapa de desplazamiento (R = x, G = y, 128 = nada) y máscara del canto, para una píldora. */
export function mapas(ancho: number, alto: number, radio: number): Mapas {
  const w = Math.max(2, Math.round(ancho)), h = Math.max(2, Math.round(alto))
  const r = Math.max(0, Math.min(radio, w / 2, h / 2))
  const clave = `${w}x${h}x${Math.round(r)}`
  const hecho = cache.get(clave)
  if (hecho) return hecho
  const bisel = Math.max(3, Math.min(r * .9, h * .22, w * .22, 10))
  const lienzo = document.createElement('canvas')
  lienzo.width = w
  lienzo.height = h
  const ctx = lienzo.getContext('2d')!
  const mapa = ctx.createImageData(w, h), mascara = ctx.createImageData(w, h)
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const px = x + .5 - w / 2, py = y + .5 - h / 2
    const qx = Math.abs(px) - (w / 2 - r), qy = Math.abs(py) - (h / 2 - r)
    const adentro = -(Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r)
    let nx = qx > qy ? 1 : 0, ny = qx > qy ? 0 : 1
    if (qx > 0 && qy > 0) { const largo = Math.hypot(qx, qy); nx = qx / largo; ny = qy / largo }
    const s = Math.min(1, Math.max(0, adentro / bisel))
    const fuerza = adentro >= 0 && adentro < bisel ? perfil[Math.round(s * (MUESTRAS - 1))] : 0
    const i = (y * w + x) * 4
    mapa.data.set([128 - Math.sign(px) * nx * fuerza * 127, 128 - Math.sign(py) * ny * fuerza * 127, 128, 255], i)
    mascara.data.set([255, 255, 255, adentro < 0 ? 0 : Math.round(255 * (1 - s * s * (3 - 2 * s)))], i)
  }
  ctx.putImageData(mapa, 0, 0)
  const desplazamiento = lienzo.toDataURL()
  ctx.putImageData(mascara, 0, 0)
  const salida = { desplazamiento, mascara: lienzo.toDataURL() }
  if (cache.size > 80) cache.delete(cache.keys().next().value!)
  cache.set(clave, salida)
  return salida
}
