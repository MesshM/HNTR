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

// Only numbers and fixed labels cross the clipboard boundary.
export function resumen(p: Prueba): string {
  return ['HNTR · Recorrido completo v1', real(p.total),
    ...p.escenas.map((e, i) => `Escena ${i + 1} · ${real(e)}`),
    ...(p.total.mostrados_fps == null ? [] : [`Con generación · ${n(p.total.mostrados_fps)} FPS mostrados`])].join('\n')
}

export function vista(esc: (v: unknown) => string, boton: (a: string, t: string, c?: string, extra?: string) => string,
  lista: Prueba[], seleccion: string[], impedimento: string): string {
  const ficha = (p: Prueba) => {
    if (!p.valida) return `${esc(p.id)} UTC · No válida · ${esc(p.motivo)}`
    const a = p.ajustes
    return esc(`${new Date(p.inicio).toLocaleString('es')} · HNTR ${p.version_hntr} · ${a.resolucion_interna} → ${a.resolucion_salida} · ${a.escalador} · Generación ${a.generacion} · RT ${a.rt_quality} · HDR ${a.hdr ? 'sí' : 'no'} · Regeneración de rayos ${a.ray_regeneration ? 'sí' : 'no'}`)
  }
  const [p, q] = seleccion.map(id => lista.find(x => x.id === id))
  let contenido = ''
  if (p?.valida) {
    const t = p.total
    const floja = p.escenas.reduce((a, b) => a.bajo1_fps <= b.bajo1_fps ? a : b)
    const limite = floja.gpu_pct == null || floja.cpu_pct == null ? 'Sin datos suficientes para identificar el límite.'
      : `Manda ${floja.gpu_pct >= 93 ? 'la gráfica' : 'el procesador'} (GPU ${n(floja.gpu_pct)} %, CPU ${n(floja.cpu_pct)} %).`
    const max = Math.max(40, ...p.escenas.map(e => e.media_fps))
    contenido = `<section class="card resultados"><p>${ficha(p)}</p>
      <div class="cifras"><div><strong>${n(t.media_fps)}</strong> FPS reales medios</div><div><strong>${n(t.bajo1_fps)}</strong> FPS · 1 % más lento</div></div>
      ${t.mostrados_fps == null ? '' : `<p>Con generación · ${n(t.mostrados_fps)} FPS mostrados</p>`}
      <h3>Media real por escena · marca en 35 FPS</h3>
      ${p.escenas.map(e => `<details><summary><span>${esc(e.nombre)}</span>
        <span class="escala"><i style="width:${100 * e.media_fps / max}%"></i><b style="left:${3500 / max}%"></b></span>
        <span>${n(e.media_fps)} FPS</span></summary>
        <p>1 % más lento ${n(e.bajo1_fps)} FPS · 0,1 % ${n(e.bajo01_fps)} FPS · Peor cuadro ${n(e.peor_ms)} ms · P99 ${n(e.p99_ms)} ms · Más de 28,57 ms ${n(e.por_encima_28_57_pct)} %</p>
        <p>GPU ${n(e.gpu_pct)} % · CPU ${n(e.cpu_pct)} % · Vídeo ${n(e.vram_mb)} MB · RAM ${n(e.ram_mb)} MB · FPS mostrados ${n(e.mostrados_fps)}</p></details>`).join('')}
      <p>La escena más floja en el 1 % más lento fue ${esc(floja.nombre)}. ${limite}</p>
      <div class="runtime-actions">${boton('compartir', 'Copiar resumen')}<span>Sin nombres ni rutas. No se envía nada.</span></div></section>`
    if (q?.valida && q.ruta === p.ruta) {
      contenido += `<section class="card resultados"><h3>Segunda menos primera · ${diferencia(t, q.total)}</h3><p>${ficha(q)}</p>` +
        p.escenas.map(e => {
          const otra = q.escenas.find(x => x.nombre === e.nombre)
          return `<p>${esc(e.nombre)} · ${otra ? diferencia(e, otra) : 'Sin escena equivalente'} </p>`
        }).join('') + '</section>'
    }
  } else if (p) contenido = `<p role="alert" class="card">${ficha(p)}</p>`
  return `<section class="card"><div><h3>Recorrido completo · unos 7 minutos</h3>
    <p>El juego se abre, recorre siete escenas y se cierra solo. No toques el PC ni cambies de ventana.</p>
    <strong>Hay explosiones y luces que destellan.</strong></div>
    ${boton('medir','Empezar prueba','primary', impedimento ? 'disabled' : '')}<span role="status">${esc(impedimento)}</span></section>
    ${contenido}<h2>Historial</h2><p>Elige una prueba para verla y otra para comparar.</p>
    ${lista.map(r => `<article class="card"><p>${ficha(r)}</p><div class="runtime-actions">
      ${r.valida ? boton('ver-prueba', seleccion.includes(r.id) ? 'Elegida ' + (seleccion.indexOf(r.id) + 1) : 'Elegir', seleccion.includes(r.id) ? 'primary' : '', `data-id="${r.id}" aria-pressed="${seleccion.includes(r.id)}"`) : ''}
      ${boton('borrar-prueba','Borrar','ghost',`data-id="${r.id}"`)}</div></article>`).join('') || '<p>No hay pruebas guardadas.</p>'}`
}
