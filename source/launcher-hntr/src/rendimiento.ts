export interface Estado {
  activa: boolean; abierto?: boolean; cancelando?: boolean
  estado?: { fase: string; escena: number; escenas: number; nombre: string; avance: number; error?: string }
}
interface Medida {
  media_fps: number; bajo1_fps: number; bajo01_fps: number; peor_ms: number; p99_ms: number
  mostrados_fps: number | null; gpu_pct: number | null; cpu_pct: number | null
  vram_mb: number | null; ram_mb: number | null; por_encima_28_57_pct: number
}
export interface Prueba {
  id: string; valida: boolean; motivo: string; inicio: string; version_hntr: string; ruta: string
  /** Solo lo pone Vulkan. */
  motor?: string
  ajustes: { resolucion_salida: string; resolucion_interna: string; escalador: string; generacion: string; rt_quality: string; hdr: boolean; ray_regeneration: boolean }
  total: Medida; escenas: (Medida & { nombre: string })[]
}

const n = (x: number | null) => x == null ? '—' : x.toLocaleString('es', { maximumFractionDigits: 2 })
const real = (m: Medida) => `${n(m.media_fps)} FPS reales · 1 % más lento ${n(m.bajo1_fps)} FPS`
const signo = (x: number) => (x > 0 ? '+' : '') + n(x)

export function diferencia(a: Medida, b: Medida): string {
  const media = b.media_fps - a.media_fps
  const bajo = b.bajo1_fps - a.bajo1_fps
  if (Math.abs(bajo) < 1 && (media === 0 || Math.abs(media) < a.media_fps / 100)) return 'Igual'
  return `Media ${signo(media)} FPS · 1 % más lento ${signo(bajo)} FPS`
}

const motor = (p: Prueba) => p.motor === 'Vulkan' ? 'Vulkan' : 'DirectX 12'

// Only numbers and fixed labels cross the clipboard boundary.
export function resumen(p: Prueba): string {
  return [`HNTR · ${motor(p)} · Recorrido completo v1`, real(p.total),
    ...p.escenas.map((e, i) => `Escena ${i + 1} · ${real(e)}`),
    ...(p.total.mostrados_fps == null ? [] : [`Con generación · ${n(p.total.mostrados_fps)} FPS mostrados`])].join('\n')
}

// The folder name is the UTC start time; runs without a result only have that.
function cuando(p: Prueba): string {
  const d = new Date(p.inicio ?? p.id.replace(/^(\d{4})(\d\d)(\d\d)-(\d\d)(\d\d)(\d\d)$/, '$1-$2-$3T$4:$5:$6Z'))
  return isNaN(+d) ? p.id : d.toLocaleString('es', { dateStyle: 'short', timeStyle: 'short' })
}

function ajustes(p: Prueba): string {
  const a = p.ajustes
  return [`HNTR ${p.version_hntr}`, motor(p), `${a.resolucion_interna} → ${a.resolucion_salida}`, a.escalador,
    a.generacion === 'No' ? 'Sin generación' : `Generación ${a.generacion}`,
    `RT ${a.rt_quality === 'custom' ? 'personalizado' : a.rt_quality}`, `HDR ${a.hdr ? 'sí' : 'no'}`,
    `Regeneración de rayos ${a.ray_regeneration ? 'sí' : 'no'}`].join(' · ')
}

export function frase(p: Prueba): { texto: string; datos: string } {
  const floja = p.escenas.reduce((a, b) => a.bajo1_fps <= b.bajo1_fps ? a : b)
  const sabe = floja.gpu_pct != null && floja.cpu_pct != null
  return {
    texto: `Tu punto más flojo es «${floja.nombre}»` + (sabe ? `: ahí manda ${floja.gpu_pct! >= 93 ? 'la gráfica' : 'el procesador'}.`
      : '. Faltan datos para saber si lo frena la gráfica o el procesador.'),
    datos: `Es la escena con el 1 % más lento más bajo: ${n(floja.bajo1_fps)} FPS.` +
      (sabe ? ` Gráfica al ${n(floja.gpu_pct)} %, procesador al ${n(floja.cpu_pct)} %.` : ''),
  }
}

export function vista(esc: (v: unknown) => string, boton: (a: string, t: string, c?: string, extra?: string) => string,
  lista: Prueba[], seleccion: string[], impedimento: string, vulkan: boolean): string {
  const ficha = (p: Prueba) => `<div class="ficha"><strong>${esc(cuando(p))}${p.valida ? '' : ' · No válida'}</strong><span>${esc(p.valida ? ajustes(p) : p.motivo)}</span></div>`
  const [p, q] = seleccion.map(id => lista.find(x => x.id === id))
  let contenido = ''
  if (p?.valida) {
    const t = p.total
    const { texto, datos } = frase(p)
    const max = Math.max(40, ...p.escenas.map(e => e.media_fps))
    contenido = `<section class="card resultados" aria-label="Resultado">${ficha(p)}
      <p class="veredicto">${esc(texto)}</p><p class="runtime-detail">${esc(datos)}</p>
      <div class="cifras"><div><strong>${n(t.media_fps)}</strong> FPS reales medios</div><div><strong>${n(t.bajo1_fps)}</strong> FPS · 1 % más lento</div></div>
      ${t.mostrados_fps == null ? '' : `<p>Con generación · ${n(t.mostrados_fps)} FPS mostrados</p>`}
      <h3>Media real por escena · marca en 35 FPS</h3>
      <div>${p.escenas.map(e => `<details><summary><span>${esc(e.nombre)}</span>
        <span class="escala" aria-hidden="true"><i style="width:${100 * e.media_fps / max}%"></i><b style="left:${3500 / max}%"></b></span>
        <span>${n(e.media_fps)} FPS</span></summary>
        <p>1 % más lento ${n(e.bajo1_fps)} FPS · 0,1 % ${n(e.bajo01_fps)} FPS · Peor cuadro ${n(e.peor_ms)} ms · P99 ${n(e.p99_ms)} ms · Más de 28,57 ms ${n(e.por_encima_28_57_pct)} %</p>
        <p>GPU ${n(e.gpu_pct)} % · CPU ${n(e.cpu_pct)} % · Vídeo ${n(e.vram_mb)} MB · RAM ${n(e.ram_mb)} MB · FPS mostrados ${n(e.mostrados_fps)}</p></details>`).join('')}</div>
      <div class="runtime-actions">${boton('compartir', 'Copiar resumen')}<span>Sin nombres ni rutas. No se envía nada.</span></div></section>`
    if (q?.valida && q.ruta === p.ruta) {
      contenido += `<section class="card resultados comparacion" aria-label="Comparación"><h3>La segunda frente a la primera</h3>
        <p class="runtime-detail">Con «+», la segunda va mejor. Segunda: ${esc(cuando(q))} · ${esc(ajustes(q))}</p>
        <dl><div><dt>Todo el recorrido</dt><dd>${diferencia(t, q.total)}</dd></div>` +
        p.escenas.map(e => {
          const otra = q.escenas.find(x => x.nombre === e.nombre)
          return `<div><dt>${esc(e.nombre)}</dt><dd>${otra ? diferencia(e, otra) : 'Sin escena equivalente'}</dd></div>`
        }).join('') + '</dl></section>'
    }
  } else if (p) contenido = `<section role="alert" class="card">${ficha(p)}</section>`
  return `<section class="card"><div><h3>Recorrido completo · unos 7 minutos</h3>
    <p>El juego se abre, recorre siete escenas y se cierra solo. No toques el PC ni cambies de ventana.</p>
    <p>Mide el motor elegido, <strong>${vulkan ? 'Vulkan' : 'DirectX 12'}</strong>, con sus ajustes. Los dos pasan por las mismas escenas; cada uno parte de una partida distinta.</p>
    <p>Tus partidas y ajustes no se tocan.</p>
    <strong>Hay explosiones y luces que destellan.</strong></div>
    ${boton('medir','Empezar prueba','primary', impedimento ? 'disabled' : '')}<span role="status">${esc(impedimento)}</span></section>
    ${contenido}<h2>Historial</h2><p>Elige una prueba para verla y otra para comparar.</p>
    ${lista.map(r => {
      const orden = seleccion.indexOf(r.id), texto = orden < 0 ? 'Elegir' : `Elegida ${orden + 1}`, fecha = esc(cuando(r))
      return `<article class="card">${ficha(r)}<div class="runtime-actions">
      ${r.valida ? boton('ver-prueba', texto, orden < 0 ? '' : 'primary', `data-id="${r.id}" aria-pressed="${orden >= 0}" aria-label="${texto}: prueba del ${fecha}"`) : ''}
      ${boton('borrar-prueba','Borrar','ghost',`data-id="${r.id}" aria-label="Borrar la prueba del ${fecha}"`)}</div></article>`
    }).join('') || '<p>No hay pruebas guardadas.</p>'}`
}
