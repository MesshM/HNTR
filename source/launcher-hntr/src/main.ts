import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { open } from '@tauri-apps/plugin-dialog'
import { vista, resumen, type Estado, type Prueba } from './rendimiento'
import { icons } from './icons'
import { scene } from './scene'
import { opcion, plegados, preajustes, secciones } from './textos'
import './estilos/theme.css'
import './estilos/lanzador.css'
import { abrirDialogo, animar, cerrarDesplegables, cerrarDialogo, iniciarVidrio, pintarIsla, ponerJugando, SUAVE, vestir } from './vidrio'

interface Inicio {
  rendimiento: boolean; restablecer: boolean; antivirus: string | null
  raiz: string; juego: string | null; listo: boolean; detalle: string; grafica: string | null; vramMib: number | null
  ramMib: number; monitores: [string, string][]; jugando: boolean; preparando: boolean; version: string; cierreGrafica: boolean
  pipelinesPendientes: boolean; vulkan: { instalado: boolean; listo: boolean; detalle: string } | null
}
interface Ajuste {
  id: string; clave: string; grupo: string; apartado: string; reinicia: boolean; nota: string; bloqueado: boolean; efectivo: string; nombre: string; etiqueta: string; leyenda: string; coste: string; tipo: string; opciones: string[]
  minimo: number; maximo: number; paso: number; unidad: string; valor: string; defecto: string
}
interface Copia { id: string; fecha: number; bytes: number }
interface Mod { id: string; nombre: string; detalle: string; activo: boolean; fijo: boolean }
interface Paso { etapa: string; hecho: number; total: number; bytes: number; bytesTotal: number }
/** Una fila de los ajustes del motor Vulkan, tal como la da él (`hntr_settings.rs`). `value` es lo que se le devuelve. */
interface FilaVk {
  key: string; group: string; section: string; title: string; help: string; value: string | null; own: boolean; blocked: string | null
  kind: 'switch' | 'choice' | 'slider' | 'text'; on?: boolean; options?: { value: string | null; label: string }[]
  min?: number; max?: number; step?: number; number?: number | null; percent?: boolean; unset?: string; text?: string
}
interface AjustesVk { rows: FilaVk[]; downloads: string[] }
interface Espacio { texturas: number; geometria: number; shaders: number; libre: number | null; geometriaEntera: number; vulkan: number }

const paginas = [['Play', 'Inicio'], ['Settings', 'Ajustes'], ['Saves', 'Partidas'], ['Mods', 'Mods'], ['System', 'Sistema'], ['Bench', 'Rendimiento']] as const
type Pagina = (typeof paginas)[number][0]
const temas: [string, string][] = [['cristal', 'Cristal'], ['ember', 'Atardecer']]

let datos: Inicio | undefined
let ajustes: Ajuste[] = []
let copias: Copia[] | undefined
let mods: Mod[] | undefined
let registro = ''
let espacio: Espacio | undefined
let pagina: Pagina = 'Play'
let seccion = 'graficos'
let buscar = ''
/** Apartados plegables que se han abierto. */
const abiertos = new Set<string>()
let paso: Paso | undefined
let desde = 0
let carga = ''

const el = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T
const esc = (v: unknown) => String(v ?? '').replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`)
const boton = (accion: string, texto: string, clase = '', extra = '') =>
  `<button type="button" class="btn ${clase}" data-accion="${accion}" ${extra}>${texto}</button>`
const peso = (bytes: number) => bytes >= 1e9 ? (bytes / 1e9).toFixed(1) + ' GB' : Math.max(1, Math.round(bytes / 1e6)) + ' MB'
const ocupado = () => !!datos && (datos.jugando || datos.preparando)

function tema(id: string): void {
  const elegido = temas.some(([t]) => t === id) ? id : 'cristal'
  document.documentElement.dataset.theme = elegido
  try { localStorage.setItem('hntr.tema', elegido) } catch { /* Solo dura esta sesión. */ }
}

/** «Cristal» entra una vez para todos; después manda lo que se elija. */
function temaInicial(): boolean {
  let guardado = 'cristal', estrena = false
  try {
    estrena = localStorage.getItem('hntr.tema.cristal') !== 'visto'
    const antes = localStorage.getItem('hntr.tema')
    guardado = estrena ? 'cristal' : antes ?? guardado
    localStorage.setItem('hntr.tema.cristal', 'visto')
    estrena &&= antes !== null
  } catch { /* Se queda el inicial. */ }
  tema(guardado)
  return estrena
}

let reloj = 0
function aviso(texto = '', error = false): void {
  window.clearTimeout(reloj)
  pintarIsla(el('notice'), texto, error)
  if (texto && !error) reloj = window.setTimeout(() => aviso(), 5000)
}

const esqueleto = (n: number) => `<div role="status" aria-label="Cargando">${'<div class="esqueleto" aria-hidden="true"></div>'.repeat(n)}</div>`
const vacio = (icono: string, texto: string) => `<div class="vacio">${icono}<p>${texto}</p></div>`

/** Las secciones entran con muelle desde el lado hacia el que se va. */
function entrar(nodo: HTMLElement, dx: number, dy: number): void {
  animar(nodo, [{ transform: `translate(${dx}px, ${dy}px) scale(.99)` }, { transform: 'none' }], SUAVE)
  for (const hijo of nodo.querySelectorAll('h1, .intro, .grupo, .preajustes, .card, .flat-rows, .adv-section, .home-view, .home-facts, .lado > *'))
    animar(hijo, [{ opacity: 0 }, { opacity: 1 }], SUAVE)
}

async function pedir<T>(orden: string, args?: Record<string, unknown>): Promise<T | undefined> {
  try { return await invoke<T>(orden, args) } catch (error) { aviso(String(error), true); return undefined }
}

function montar(): void {
  el('app').innerHTML = `
  <div class="app-frame" id="app-frame">
    <header class="top vidrio" data-tauri-drag-region>
      <div class="brand" data-tauri-drag-region><img class="brand-mark" src="/icon.svg" alt="" width="32" height="32" draggable="false"><b data-tauri-drag-region>HNTR</b></div>
      <nav class="nav" role="tablist" aria-label="Páginas">
        ${paginas.map(([id, texto]) => `<button class="nv" id="tab-${id}" ${id === 'Bench' ? 'hidden disabled' : ''} role="tab" data-pagina="${id}" aria-controls="page-${id}">${texto}</button>`).join('')}
      </nav>
      <div class="grow" data-tauri-drag-region></div>
      <div class="win-controls" role="group" aria-label="Ventana">
        <button type="button" class="win-btn" data-accion="minimizar" aria-label="Minimizar">${icons.winMin}</button>
        <button type="button" class="win-btn" data-accion="maximizar" aria-label="Maximizar">${icons.winMax}</button>
        <button type="button" class="win-btn close" data-accion="cerrar" aria-label="Cerrar">${icons.winClose}</button>
      </div>
    </header>
    <main class="canvas" id="canvas">
      <section class="page" id="page-Play" role="tabpanel" aria-labelledby="tab-Play">
        <div class="home vidrio" id="home"><div class="home-view" id="home-view">${scene()}
          <div class="listo">
            <div role="status"><strong id="home-title"></strong><span id="home-detail"></span></div>
            <button type="button" class="btn primary btn-launch" id="home-launch" data-accion="principal"></button>
            <div class="cierre" id="home-cierre" hidden><span>La última partida se cerró por un fallo de la gráfica.</span>${boton('estable', 'Abrir en modo estable', 'sm')}</div>
            <div class="cierre" id="home-pipelines" hidden><span>Faltan pipelines por compilar; si no, el juego lo hace al abrir.</span>${boton('preparar', 'Compilar ahora', 'sm')}</div>
            <div class="shader-progress" id="home-progress" hidden><div><span class="shader-pct" id="pct"></span><span id="pct-texto"></span></div>
              <div class="progress-track" id="pista" role="progressbar" aria-label="Progreso"><div class="progress-fill" id="relleno"></div></div></div>
          </div>
        </div>
        <dl class="home-facts" id="home-facts"></dl>
        <div class="home-foot"><span id="home-version"></span><span id="home-teclas"></span></div></div>
      </section>
      <div class="after-play">
        <section class="page" id="page-Settings" role="tabpanel" aria-labelledby="tab-Settings"><div class="ajustes" id="pane-Settings"></div></section>
        ${paginas.slice(2).map(([id, texto]) => `<section class="page" id="page-${id}" role="tabpanel" aria-labelledby="tab-${id}">
          <div class="hoja vidrio"><div class="desliza" id="desliza-${id}"><h1 aria-hidden="true">${texto}</h1><div id="pane-${id}"></div></div></div></section>`).join('')}
        <footer class="actionbar losa"><div class="foot-status"><strong id="pie-titulo"></strong><span id="pie-detalle"></span></div>
          <button type="button" class="btn primary btn-launch" id="pie-launch" data-accion="principal"></button></footer>
      </div>
    </main>
    <div class="notices" id="notices"><div class="notice" id="notice" role="status" hidden></div></div>
  </div>
  <dialog class="hntr-dialogo" id="dialogo"><p id="dialogo-texto"></p><div class="runtime-actions">${boton('no', 'Cancelar', 'ghost')}${boton('si', 'Aceptar', 'primary')}</div></dialog>`
}

function preguntar(texto: string): Promise<boolean> {
  const caja = el<HTMLDialogElement>('dialogo')
  el('dialogo-texto').textContent = texto
  abrirDialogo(caja)
  return new Promise(listo => caja.addEventListener('close', () => listo(caja.returnValue === 'si'), { once: true }))
}

const etapas: Record<string, string> = {
  CheckingSource: 'Comprobando el juego', Converting: 'Convirtiendo el juego', VerifyingConversion: 'Verificando la conversión',
  VerifyingExistingTextures: 'Comprobando texturas ya hechas', BakingTextures: 'Preparando texturas', VerifyingTextures: 'Verificando texturas',
  BakingShaders: 'Preparando shaders', VerifyingShaders: 'Verificando shaders', CompilingPipelines: 'Compilando pipelines', PreparingGeometry: 'Preparando geometría', Complete: 'Terminado',
  VulkanComponentes: 'Descargando los componentes de Vulkan', VulkanPartidas: 'Copiando tus partidas', VulkanShaders: 'Preparando los shaders de Vulkan',
}

function estado(): [string, string, string, boolean] {
  if (!datos) return ['Cargando…', '', 'Jugar', false]
  if (datos.jugando) {
    const s = Math.floor((Date.now() - desde) / 1000)
    return ['Jugando', carga || `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, '0')} s`, 'Jugando', false]
  }
  if (datos.preparando) return [etapas[paso?.etapa ?? ''] ?? 'Preparando…', 'Puedes pausar y seguir más tarde.', 'Pausar', true]
  if (datos.vulkan && datos.juego) {
    if (!datos.vulkan.instalado) return ['Falta el motor Vulkan', datos.vulkan.detalle + ' Elige DirectX 12 en Ajustes → Avanzado.', 'Jugar', false]
    if (!datos.vulkan.listo) return ['Falta preparar Vulkan', 'Se hace una vez. No toca lo preparado para DirectX 12.', 'Preparar Vulkan', true]
    return ['Listo para jugar', [datos.grafica, 'Vulkan'].filter(Boolean).join(' · '), 'Jugar', true]
  }
  if (!datos.listo) return ['Solo falta un paso', datos.detalle || 'Preparamos el juego una vez. Ocupa unos 65 GB.', datos.juego ? 'Preparar juego' : 'Elegir carpeta del juego', true]
  return ['Listo para jugar', [datos.grafica, datos.vramMib ? Math.round(datos.vramMib / 1024) + ' GB' : ''].filter(Boolean).join(' · '), 'Jugar', true]
}

const valor = (id: string) => ajustes.find(a => a.id === id)
const ver = (id: string) => { const a = valor(id); return a ? opcion(a.clave, a.valor) : '—' }

/** Lo que de verdad hará el juego, según el mismo resolvedor que usa el arranque. */
function generacion(): string {
  const real = valor('graphics.fg_multiplier')?.efectivo
  return real && real !== 'off' ? opcion('fg_multiplier', real) : 'No'
}

let ajustesVk: AjustesVk | undefined

/** Con Vulkan elegido y su motor en su sitio, los ajustes que se ven son los suyos. */
const enVulkan = () => !!datos?.vulkan?.instalado && !!ajustesVk
const filaVk = (clave: string) => ajustesVk?.rows.find(f => f.key === clave)

function verVk(clave: string): string {
  const f = filaVk(clave)
  if (!f) return '—'
  if (f.kind === 'switch') return f.on ? 'Sí' : 'No'
  return f.options?.find(o => o.value === f.value)?.label ?? f.text ?? '—'
}

async function leerVk(): Promise<void> {
  ajustesVk = datos?.vulkan?.instalado ? await pedir<AjustesVk>('ajustes_vulkan') ?? ajustesVk : undefined
}

/** Las secciones a la vista: las de HNTR, o los grupos del motor Vulkan y la elección de API. */
function seccionesDe(): [string, string, string][] {
  if (!enVulkan()) return secciones
  return [...[...new Set(ajustesVk!.rows.map(f => f.group))].map((g): [string, string, string] => ['vk:' + g, g, 'Ajustes del motor Vulkan. No cambian los de DirectX 12.']),
    ['motor', 'Motor', 'Qué API usa el juego.']]
}

function pintarEstado(): void {
  ponerJugando(!!datos?.jugando)
  const [titulo, detalle, texto, activo] = estado()
  for (const [id, t] of [['home-title', titulo], ['home-detail', detalle], ['pie-titulo', titulo], ['pie-detalle', detalle]]) el(id).textContent = t
  const parar = datos?.preparando
  for (const id of ['home-launch', 'pie-launch']) {
    const b = el<HTMLButtonElement>(id)
    b.innerHTML = `${parar ? icons.stop : icons.play}<span>${texto}</span>`
    b.disabled = !activo
  }
  // Solo si el motor conoce el modo estable.
  el('home-cierre').hidden = !(datos?.cierreGrafica && datos.listo && !ocupado() && valor('diag.safe_mode'))
  el('home-pipelines').hidden = !(datos?.pipelinesPendientes && datos.listo && !datos.vulkan && !ocupado())
  const barra = !!parar && !!paso
  el('home-progress').hidden = !barra
  if (barra && paso) {
    const parte = paso.bytesTotal ? paso.bytes / paso.bytesTotal : paso.total ? paso.hecho / paso.total : 0
    const pct = Math.min(100, Math.floor(parte * 100))
    el('pct').textContent = pct + ' %'
    el('pct-texto').textContent = paso.bytesTotal ? `${peso(paso.bytes)} de ${peso(paso.bytesTotal)}` :
      paso.etapa === 'PreparingGeometry' ? `${peso(paso.bytes)} escritos` : paso.total ? `${paso.hecho} de ${paso.total}` : ''
    el('relleno').style.transform = `translateX(${pct - 100}%)`
    el('pista').setAttribute('aria-valuenow', String(pct))
  }
  el('home-version').textContent = datos ? 'HNTR ' + datos.version : ''
  el('home-teclas').textContent = datos?.vulkan ? 'En el juego: F3 contador · los ajustes, en el menú de pausa' : 'En el juego: F9 contador · F10 ajustes'
  const preajuste = preajustes.find(([v]) => v === valor('meta.profile')?.valor)?.[1] ?? 'Personalizado'
  const escalado = valor('graphics.upscaler')?.valor === 'off' ? 'No' : `${ver('graphics.upscaler')} ${ver('graphics.upscaler_mode')}`
  const generaVk = filaVk('display.frame_generation')?.value !== '"off"' && filaVk('display.frame_generation')
  el('home-facts').innerHTML = (enVulkan() ? [
    ['Gráficos', verVk('graphics.preset')],
    ['Pantalla', verVk('display.output') + (filaVk('display.hdr')?.on ? ' · HDR' : '')],
    ['Escalado', [verVk('display.upscaler'), filaVk('display.upscaler_quality') && verVk('display.upscaler_quality'), generaVk && `${verVk('display.frame_generation')} ${verVk('display.frame_generation_frames')}`].filter(Boolean).join(' · ')],
    ['Contador', verVk('display.perf_hud')],
  ] : [
    ['Gráficos', preajuste],
    ['Pantalla', ver('display.resolution') + (valor('display.hdr')?.valor === 'on' ? ' · HDR' : '')],
    ['Escalado', generacion() === 'No' ? escalado : `${escalado} · ${generacion()}`],
    ['Contador', ver('ui.perf_overlay')],
  ]).map(([t, d]) => `<div><dt>${t}</dt><dd>${esc(d)}</dd></div>`).join('')
}

function control(a: Ajuste, nombre: string): string {
  const id = 'aj-' + a.id, comun = `id="${esc(id)}" data-ajuste="${esc(a.id)}" aria-label="${esc(nombre)}"${ocupado() || a.bloqueado ? ' disabled' : ''}`
  if (a.tipo === 'interruptor') return `<span class="switch"><input type="checkbox" role="switch" ${comun}${a.valor === 'on' ? ' checked' : ''}><span class="switch-track" aria-hidden="true"></span></span>`
  if (a.tipo === 'lista' || a.tipo === 'monitor') {
    const lista: [string, string][] = a.tipo === 'monitor' ? [...(datos?.monitores ?? [])] : a.opciones.map(o => [o, opcion(a.clave, o)])
    // Un valor guardado que ya no se ofrece se sigue viendo; no se cambia solo.
    if (!lista.some(([v]) => v === a.valor)) lista.push([a.valor, `${opcion(a.clave, a.valor)} (guardado)`])
    return `<div class="select-wrap"><select class="select-native" ${comun}>${lista.map(([v, t]) => `<option value="${esc(v)}"${v === a.valor ? ' selected' : ''}>${esc(t)}</option>`).join('')}</select><span class="select-chevron">${icons.chevron}</span></div>`
  }
  if (a.tipo === 'deslizador') return `<div class="slider-control"><input type="range" class="slider-input" ${comun} min="${a.minimo}" max="${a.maximo}" step="${a.paso}" value="${esc(a.valor)}"><output class="slider-readout">${esc(a.valor)} ${a.unidad}</output></div>`
  return `<input class="input" ${comun} inputmode="${a.tipo === 'numero' ? 'numeric' : 'text'}" value="${esc(a.valor)}">`
}

function controlVk(f: FilaVk): string {
  const comun = `id="vk-${esc(f.key)}" data-vk="${esc(f.key)}" aria-label="${esc(f.title)}"${ocupado() || f.blocked ? ' disabled' : ''}`
  if (f.kind === 'switch') return `<span class="switch"><input type="checkbox" role="switch" ${comun}${f.on ? ' checked' : ''}><span class="switch-track" aria-hidden="true"></span></span>`
  if (f.kind === 'choice') return `<div class="select-wrap"><select class="select-native" ${comun}>${f.options!.map((o, i) => `<option value="${i}"${o.value === f.value ? ' selected' : ''}>${esc(o.label)}</option>`).join('')}</select><span class="select-chevron">${icons.chevron}</span></div>`
  if (f.kind === 'slider') return `<div class="slider-control"><input type="range" class="slider-input" ${comun} min="${f.min}" max="${f.max}" step="${f.step}" value="${f.number ?? (f.min! + f.max!) / 2}"><output class="slider-readout">${esc(f.number == null ? f.unset! : lecturaVk(f, f.number))}</output></div>`
  return `<input class="input" ${comun} value="${esc(f.text ?? '')}">`
}

const lecturaVk = (f: FilaVk, n: number) => f.percent ? `${Math.round(n * 100)} %` : f.key.startsWith('display.fov_') ? `${n}°` : String(Math.round(n * 1000) / 1000).replace('.', ',')

function pintaFilaVk(f: FilaVk): string {
  return `<div class="setting-row${f.own ? ' is-modified' : ''}"><div class="setting-info"><div class="setting-label-row">
    <label class="setting-label" for="vk-${esc(f.key)}">${esc(f.title)}</label></div>
    ${f.help ? `<p class="setting-desc">${esc(f.help)}</p>` : ''}${f.blocked ? `<p class="setting-nota">${esc(f.blocked)}</p>` : ''}</div>
    <div class="setting-control-cell">${f.own && !ocupado() ? `<button type="button" class="btn sm icon-only ghost" data-vk-volver="${esc(f.key)}" title="Volver al valor inicial" aria-label="Volver al valor inicial: ${esc(f.title)}">${icons.revert}</button>` : ''}${controlVk(f)}</div></div>`
}

/** Las filas de Vulkan, apartado por apartado y en el orden que da el motor. */
function apartadosVk(lista: FilaVk[]): string {
  const grupos = new Map<string, FilaVk[]>()
  for (const f of lista) grupos.set(f.section, [...(grupos.get(f.section) ?? []), f])
  return [...grupos].map(([nombre, filas]) => `<h2 class="bloque">${esc(nombre)}</h2><div class="grupo">${filas.map(pintaFilaVk).join('')}</div>`).join('')
}

function filasVk(): string {
  const aviso = ocupado() ? '<p class="setting-nota">Con el juego abierto, cambia los ajustes en su menú de pausa.</p>' : ''
  const faltan = ajustesVk!.downloads.length ? `<p class="setting-nota">Antes de jugar se descargará: ${esc(ajustesVk!.downloads.join(', '))}.</p>` : ''
  const q = plano(buscar.trim())
  if (q) {
    const lista = ajustesVk!.rows.filter(f => plano([f.title, f.help, f.section, f.group, f.key].join(' ')).includes(q))
    return `<h1>Resultados</h1>${aviso}${[...new Set(lista.map(f => f.group))].map(g => `<h2 class="seccion">${esc(g)}</h2>${apartadosVk(lista.filter(f => f.group === g))}`).join('') || '<p class="setting-desc">No hay ajustes con ese nombre.</p>'}`
  }
  const [id, nombre, intro] = seccionesDe().find(([id]) => id === seccion) ?? seccionesDe()[0]
  seccion = id
  const cuerpo = id === 'motor' ? apartados(ajustes.filter(a => a.id === 'graphics.renderer'), false) : apartadosVk(ajustesVk!.rows.filter(f => 'vk:' + f.group === id))
  return `<h1>${esc(nombre)}</h1><p class="intro">${esc(intro)}</p>${aviso}${faltan}${cuerpo}`
}

async function guardarVk(clave: string, nuevo: string | null): Promise<void> {
  const lista = await pedir<AjustesVk>('cambiar_vulkan', { clave, valor: nuevo })
  if (lista) ajustesVk = lista
  repintarFilas('vk-' + clave)
  pintarEstado()
}

function fila(a: Ajuste): string {
  const cambiado = a.valor !== a.defecto
  return `<div class="setting-row${cambiado ? ' is-modified' : ''}"><div class="setting-info"><div class="setting-label-row">
    <label class="setting-label" for="aj-${esc(a.id)}">${esc(a.nombre)}</label>${a.etiqueta ? `<span class="chip">${esc(a.etiqueta)}</span>` : ''}${a.reinicia ? '<span class="chip reinicia" tabindex="0" title="Si lo cambias desde el menú F10, hay que reiniciar el juego.">Pide reiniciar</span>' : ''}</div>
    ${a.leyenda ? `<p class="setting-desc">${esc(a.leyenda)}</p>` : ''}${a.coste ? `<p class="setting-coste">${esc(a.coste)}</p>` : ''}${a.nota ? `<p class="setting-nota">${esc(a.nota)}</p>` : ''}</div>
    <div class="setting-control-cell">${cambiado && !ocupado() && !a.bloqueado ? `<button type="button" class="btn sm icon-only ghost" data-volver="${esc(a.id)}" title="Volver al valor inicial" aria-label="Volver al valor inicial: ${esc(a.nombre)}">${icons.revert}</button>` : ''}${control(a, a.nombre)}</div></div>`
}

const plano = (t: string) => t.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '')

function tarjetas(a: Ajuste): string {
  const bloqueo = ocupado() ? ' disabled' : ''
  return `<h2 class="bloque">Preajuste</h2><div class="preajustes">${preajustes.filter(([v]) => a.opciones.includes(v)).map(([v, t, d]) =>
    `<button type="button" class="preajuste" id="pre-${v}" data-preajuste="${v}" aria-pressed="${a.valor === v}"${bloqueo}><b>${t}</b><span>${d}</span></button>`).join('')}</div>
    <p class="setting-desc">${esc(a.leyenda)}</p>`
}

/** Las filas de una sección, apartado por apartado. */
function apartados(lista: Ajuste[], plegar: boolean): string {
  const grupos = new Map<string, Ajuste[]>()
  for (const a of lista) grupos.set(a.apartado, [...(grupos.get(a.apartado) ?? []), a])
  return [...grupos].map(([nombre, filas]) => {
    const preajuste = filas.find(a => a.id === 'meta.profile')
    const resto = filas.filter(a => a !== preajuste)
    const cuerpo = resto.length ? `<div class="grupo">${resto.map(fila).join('')}</div>` : ''
    if (preajuste) return tarjetas(preajuste) + cuerpo
    if (plegar && plegados.has(nombre)) return `<details data-apartado="${esc(nombre)}"${abiertos.has(nombre) ? ' open' : ''}><summary>${esc(nombre)} <small>${filas.length} ajustes</small></summary>${cuerpo}</details>`
    return `<h2 class="bloque">${esc(nombre)}</h2>${cuerpo}`
  }).join('')
}

function filas(): string {
  if (enVulkan()) return filasVk()
  if (!secciones.some(([id]) => id === seccion)) seccion = 'avanzado'
  const aviso = ocupado() ? '<p class="setting-nota">Con el juego abierto, cambia los ajustes con F10.</p>' : ''
  const q = plano(buscar.trim())
  if (q) {
    const lista = ajustes.filter(a => plano([a.nombre, a.etiqueta, a.leyenda, a.apartado, a.clave].join(' ')).includes(q))
    return `<h1>Resultados</h1>${aviso}${secciones.map(([id, nombre]) => {
      const suyos = lista.filter(a => a.grupo === id)
      return suyos.length ? `<h2 class="seccion">${nombre}</h2>${apartados(suyos, false)}` : ''
    }).join('') || '<p class="setting-desc">No hay ajustes con ese nombre.</p>'}`
  }
  const [, nombre, intro] = secciones.find(([id]) => id === seccion)!
  return `<h1>${nombre}</h1><p class="intro">${intro}</p>${aviso}${apartados(ajustes.filter(a => a.grupo === seccion), true)}`
}

function marcarSeccion(): void {
  for (const b of document.querySelectorAll<HTMLElement>('[data-seccion]'))
    b.setAttribute('aria-selected', String(!buscar.trim() && b.dataset.seccion === seccion))
}

function pintarAjustes(): void {
  cerrarDesplegables()
  el('pane-Settings').innerHTML = `<div class="lado vidrio">
    <div class="search-wrap"><input class="input" id="buscar" type="search" placeholder="Buscar un ajuste" aria-label="Buscar un ajuste" value="${esc(buscar)}"></div>
    <div class="secciones" role="tablist" aria-label="Secciones" aria-orientation="vertical">${seccionesDe().map(([id, t]) => `<button type="button" class="seccion-btn" role="tab" data-seccion="${esc(id)}">${esc(t)}</button>`).join('')}</div>
    ${datos?.restablecer ? boton('restablecer', 'Restablecer todo', 'sm', ocupado() ? 'disabled' : '') : ''}</div>
    <div class="hoja vidrio"><div class="settings-content" id="filas">${filas()}</div></div>`
  marcarSeccion()
  vestir(el('pane-Settings'))
}

/** Vuelve a dibujar las filas sin mover la lista ni el foco. */
function repintarFilas(foco?: string): void {
  const caja = el('filas'), arriba = caja.scrollTop
  cerrarDesplegables()
  caja.innerHTML = filas()
  vestir(caja)
  caja.scrollTop = arriba
  if (foco) document.getElementById(foco)?.focus({ preventScroll: true })
}

function nuevasFilas(): void {
  const caja = el('filas')
  cerrarDesplegables()
  caja.innerHTML = filas()
  vestir(el('pane-Settings'))
  caja.scrollTop = 0
}

function pintarPartidas(): void {
  const bloqueo = ocupado() ? 'disabled' : ''
  el('pane-Saves').innerHTML = `<section class="card save-current"><p class="runtime-detail">Tus partidas están en la carpeta de HNTR, dentro de «data».</p>
    <div class="runtime-actions">${boton('copia', 'Crear copia', 'primary', bloqueo)}${boton('carpeta', 'Abrir carpeta', '', 'data-cual="partidas"')}</div></section>
    ${datos?.vulkan?.instalado ? `<section class="card save-current"><p class="runtime-detail">Vulkan guarda sus partidas aparte, en «vulkan\\saves». Lo que avances ahí no pasa a DirectX 12.</p>
    <div class="runtime-actions">${boton('partidas-vulkan', 'Copiar mis partidas a Vulkan', '', bloqueo)}</div></section>` : ''}
    <div class="adv-section"><h3 class="adv-section-title">Copias de seguridad</h3>${!copias ? esqueleto(3) : copias.map(c => `<article class="runtime-row"><div class="runtime-info">
      <h3 class="runtime-title">${esc(new Date(c.fecha * 1000).toLocaleString('es'))}</h3><p class="runtime-detail">${peso(c.bytes)}</p></div>
      <div class="runtime-actions">${boton('restaurar', 'Restaurar', 'ghost', `data-id="${esc(c.id)}" ${bloqueo}`)}</div></article>`).join('') || vacio(icons.copy, 'Todavía no hay copias.')}</div>`
}

function pintarMods(): void {
  const bloqueo = ocupado()
  el('pane-Mods').innerHTML = `<section class="card save-current"><p class="runtime-detail">Los cambios se aplican la próxima vez que juegues.</p>
    <div class="runtime-actions">${boton('instalar', 'Instalar mod', 'primary', bloqueo ? 'disabled' : '')}${boton('carpeta', 'Abrir carpeta', '', 'data-cual="mods"')}</div></section>
    <div class="flat-rows">${!mods ? esqueleto(3) : mods.map(m => `<div class="setting-row"><div class="setting-info"><span class="setting-label">${esc(m.nombre)}</span><p class="setting-desc">${esc(m.detalle)}</p></div>
      <div class="setting-control-cell"><span class="switch"><input type="checkbox" role="switch" data-mod="${esc(m.id)}" aria-label="${esc(m.nombre)}"${m.activo ? ' checked' : ''}${m.fijo || bloqueo ? ' disabled' : ''}><span class="switch-track" aria-hidden="true"></span></span></div></div>`).join('') || vacio(icons.mods, 'No hay mods instalados.')}</div>`
  vestir(el('pane-Mods'))
}

function pintarSistema(): void {
  const actual = document.documentElement.dataset.theme
  const dato = (t: string, d: string, extra = '') => `<div class="setting-row"><div class="setting-info"><span class="setting-label">${t}</span><p class="setting-desc selectable">${esc(d)}</p></div><div class="setting-control-cell">${extra}</div></div>`
  const bloqueo = ocupado() ? 'disabled' : ''
  el('pane-System').innerHTML = `<div class="flat-rows">
    ${dato('Carpeta de HNTR', datos?.raiz ?? '', boton('carpeta', 'Abrir', 'sm', 'data-cual="raiz"'))}
    ${dato('Carpeta del juego', datos?.juego ?? 'Sin elegir', boton('elegir', 'Cambiar', 'sm', bloqueo))}
    ${dato('Archivos preparados', datos?.listo ? 'Ejecutable, shaders y texturas listos' : datos?.detalle || 'Sin preparar', boton('preparar', 'Volver a preparar', 'sm', bloqueo || (datos?.juego ? '' : 'disabled')))}
    ${dato('Equipo', [datos?.grafica, datos ? Math.round(datos.ramMib / 1024) + ' GB de RAM' : ''].filter(Boolean).join(' · '))}
    <div class="setting-row"><div class="setting-info"><span class="setting-label">Color del lanzador</span></div><div class="setting-control-cell"><div class="segmented" role="radiogroup" aria-label="Color del lanzador">
      ${temas.map(([id, t]) => `<button type="button" class="seg-btn" role="radio" data-tema="${id}" aria-checked="${id === actual}">${t}</button>`).join('')}</div></div></div></div>
    <div class="adv-section"><h3 class="adv-section-title">Espacio</h3>${!espacio ? esqueleto(3) : `<div class="flat-rows">
    ${dato('Texturas preparadas', peso(espacio.texturas))}
    ${dato('Geometría preparada', `${espacio.geometria ? peso(espacio.geometria) : 'Sin preparar'}. Geometría, animaciones y rutas ya descomprimidas. ${valor('graphics.prepared_pieces')?.valor === 'off' ? 'Ahora el juego no la usa: enciende «Geometría preparada» en Ajustes.' : 'El juego la usa al jugar.'}`,
      boton('geometria', 'Preparar', 'sm', bloqueo || (datos?.juego ? '' : 'disabled')) + (espacio.geometria ? boton('borrar-geometria', 'Borrar', 'sm ghost', bloqueo) : ''))}
    ${dato('Shaders y pipelines', peso(espacio.shaders))}
    ${datos?.vulkan || espacio.vulkan ? dato('Caché de Vulkan', `${peso(espacio.vulkan)}. Solo la usa el motor Vulkan.`,
      boton('carpeta', 'Abrir', 'sm', 'data-cual="vulkan"') + (espacio.vulkan ? boton('borrar-vulkan', 'Borrar', 'sm ghost', bloqueo) : '')) : ''}
    ${espacio.libre == null ? '' : dato('Libre en este disco', peso(espacio.libre))}</div>`}</div>
    <div class="adv-section"><h3 class="adv-section-title">Último registro</h3><div class="runtime-actions">${boton('registro', 'Actualizar', 'sm')}${boton('carpeta', 'Abrir registros', 'sm', 'data-cual="registros"')}</div>
    <pre class="hntr-registro selectable" id="registro" tabindex="0">${esc(registro || 'Sin registros.')}</pre></div>`
  vestir(el('pane-System'))
}

let pruebas: Prueba[] = []
let elegidas: string[] = []
let midiendo = ''
let externo: boolean | undefined
/** Lo último que se leyó bien: un estado.json a medio escribir no hace retroceder la barra. */
let ultimo: Estado['estado']
let consultando = false

function pintarPruebas(): void {
  if (pagina !== 'Bench' || !datos?.rendimiento) return
  const panel = el('pane-Bench')
  if (midiendo) {
    if (!el('avance-prueba')) {
      panel.innerHTML = `<section class="card resultados"><h3 role="status" id="escena">Cargando…</h3>
        <div class="progress-track" id="avance-prueba" role="progressbar" aria-label="Recorrido" aria-valuemin="0" aria-valuemax="100"><div class="progress-fill"></div></div>
        <p>No toques el PC ni cambies de ventana. El juego se cierra solo.</p>
        ${boton('cancelar-prueba', 'Cancelar')}</section>`
      vestir(panel)
    }
    return
  }
  const impedimento = datos.jugando || externo ? 'Cierra el juego para empezar.' :
    datos.vulkan && !datos.vulkan.listo ? 'Prepara Vulkan en Inicio.' :
    datos.preparando || !datos.vulkan && !datos.listo ? 'Prepara el juego en Inicio.' : externo == null ? 'Comprobando…' : ''
  panel.innerHTML = vista(esc, boton, pruebas, elegidas, impedimento, !!datos.vulkan)
  vestir(panel)
}

async function historial(): Promise<void> {
  pruebas = await pedir<Prueba[]>('listar_pruebas') ?? pruebas
  elegidas = elegidas.filter(id => pruebas.some(p => p.id === id))
  pintarPruebas()
}

async function consultar(): Promise<void> {
  if (consultando || !datos?.rendimiento || (!midiendo && pagina !== 'Bench')) return
  consultando = true
  try {
    const info = await pedir<Estado>('estado_prueba')
    if (!info) return
    if (info.activa) {
      midiendo ||= 'actual'
      pintarPruebas()
      const barra = el('avance-prueba')
      if (!barra) return
      const e = ultimo = info.estado ?? ultimo
      const pct = Math.round(Math.max(0, Math.min(1, Number(e?.avance) || 0)) * 100)
      barra.setAttribute('aria-valuenow', String(pct))
      barra.querySelector<HTMLElement>('.progress-fill')!.style.transform = `translateX(${pct - 100}%)`
      el('escena').textContent = info.cancelando ? 'Cancelando…' : e?.fase === 'escena' ?
        `Escena ${e.escena} de ${e.escenas} · ${e.nombre} · ${pct} %` :
        e?.fase === 'terminada' ? 'Comprobando las partidas…' : e?.error || 'Cargando…'
      el('pane-Bench').querySelector('button')!.disabled = !!info.cancelando
    } else if (midiendo) {
      const id = midiendo
      midiendo = ''
      ultimo = undefined
      externo = info.abierto
      elegidas = [id]
      await recargar()
      await historial()
      // Al reabrir la página no se sabe la fecha de la prueba: es la más reciente.
      if (id === 'actual' && pruebas[0]) { elegidas = [pruebas[0].id]; pintarPruebas() }
      el('desliza-Bench').scrollTop = 0
      if (pagina === 'Bench') el('pane-Bench').querySelector('button')?.focus({ preventScroll: true })
      if (pagina !== 'Bench') aviso('La prueba terminó. Consulta Rendimiento.')
    } else if (externo !== info.abierto) {
      externo = info.abierto
      pintarPruebas()
    }
  } finally { consultando = false }
}

function pintar(): void {
  const tab = el<HTMLButtonElement>('tab-Bench')
  tab.hidden = tab.disabled = !datos?.rendimiento
  pintarPruebas()
  pintarEstado(); pintarAjustes(); pintarPartidas(); pintarMods(); pintarSistema()
}

async function recargar(): Promise<void> {
  datos = await pedir<Inicio>('inicio') ?? datos
  ajustes = await pedir<Ajuste[]>('leer_ajustes') ?? ajustes
  await leerVk()
  pintar()
}

async function ir(id: Pagina): Promise<void> {
  const orden = (p: Pagina) => paginas.findIndex(([x]) => x === p)
  const lado = Math.sign(orden(id) - orden(pagina))
  pagina = id
  cerrarDesplegables()
  for (const [p] of paginas) {
    el('tab-' + p).setAttribute('aria-selected', String(p === id))
    el('page-' + p).classList.toggle('current', p === id)
  }
  el('canvas').dataset.screen = id
  vestir(document.querySelector<HTMLElement>('.top')!)
  if (lado) entrar(el('page-' + id), lado * 36, 0)
  if (id === 'Bench') { externo = undefined; pintarPruebas(); await consultar(); if (!midiendo) await historial() }
  if (id === 'Saves') { copias = await pedir<Copia[]>('copias') ?? copias ?? []; pintarPartidas() }
  if (id === 'Mods') { mods = await pedir<Mod[]>('lista_mods') ?? mods ?? []; pintarMods() }
  if (id === 'System') {
    registro = await pedir<string>('registro') ?? registro
    pintarSistema()
    const r = el('registro'); r.scrollTop = r.scrollHeight
    await medirEspacio()
  }
}

/** Recorrer las carpetas tarda un momento: la página se ve antes y se repinta al saberlo. */
async function medirEspacio(): Promise<void> {
  espacio = await pedir<Espacio>('espacio') ?? espacio
  pintarSistema()
}

async function prepararGeometria(): Promise<void> {
  if (!datos) return
  await medirEspacio()
  const falta = espacio ? Math.max(0, espacio.geometriaEntera - espacio.geometria) : 0
  const libre = espacio?.libre == null ? '' : ` Quedan ${peso(espacio.libre)} libres.`
  if (!await preguntar(`La geometría preparada ocupa unos ${peso(espacio?.geometriaEntera ?? 127e9)}; faltan unos ${peso(falta)}.${libre} Siempre quedan 40 GB libres: si no cabe, se para. Se puede pausar y seguir. ¿Preparar ahora?`)) return
  datos.preparando = true
  paso = undefined
  aviso()
  try { await invoke('preparar_geometria') } catch (error) { await recargar(); aviso(String(error), true); return }
  void ir('Play')
  pintar()
}

async function guardar(id: string, nuevo: string): Promise<void> {
  const lista = await pedir<Ajuste[]>('cambiar_ajuste', { id, valor: nuevo })
  if (lista) ajustes = lista
  repintarFilas(id === 'meta.profile' ? 'pre-' + nuevo : 'aj-' + id)
  // El otro motor puede faltar o estar sin preparar, y trae sus propias secciones.
  if (id === 'graphics.renderer') {
    datos = await pedir<Inicio>('inicio') ?? datos
    await leerVk()
    seccion = enVulkan() ? 'motor' : 'avanzado'
    pintarAjustes(); pintarPartidas()
    document.getElementById('aj-' + id)?.focus({ preventScroll: true })
  }
  pintarEstado()
}

async function preparar(origen: string): Promise<void> {
  if (!datos) return
  // Antes de pedirla: puede terminar, o fallar, antes de que responda la orden.
  datos.preparando = true
  paso = undefined
  aviso()
  try { await invoke('preparar', { origen }) } catch (error) { await recargar(); aviso(String(error), true); return }
  void ir('Play')
  pintar()
}

async function prepararVulkan(): Promise<void> {
  if (!datos) return
  const faltan = ajustesVk?.downloads.length ? ` Descarga de internet, de quien los hace: ${ajustesVk.downloads.join(', ')}.` : ''
  if (!await preguntar(`Se van a preparar los shaders de Vulkan en su propia carpeta. Puede tardar y se puede pausar.${faltan} La primera vez copia tus partidas. ¿Seguir?`)) return
  datos.preparando = true
  paso = undefined
  aviso()
  try { await invoke('preparar_vulkan') } catch (error) { await recargar(); aviso(String(error), true); return }
  void ir('Play')
  pintar()
}

async function elegir(): Promise<void> {
  const dir = await open({ directory: true, title: 'Elige la carpeta de tu juego' })
  if (typeof dir === 'string') await preparar(dir)
}

async function principal(estable = false): Promise<void> {
  if (!datos) return
  if (datos.preparando) return void pedir('cancelar_preparacion')
  if (datos.vulkan && datos.juego && !estable) {
    if (!datos.vulkan.listo) return prepararVulkan()
  } else if (!datos.listo) return datos.juego ? preparar(datos.juego) : elegir()
  datos.jugando = true
  desde = Date.now()
  carga = 'Abriendo el juego…'
  aviso()
  try { await invoke('jugar', { estable }) } catch (error) { await recargar(); aviso(String(error), true); return }
  pintar()
}

/** El botón gira mientras dura su orden. */
async function ocupando<T>(boton: HTMLElement, tarea: Promise<T>): Promise<T> {
  boton.setAttribute('aria-busy', 'true')
  try { return await tarea } finally { boton.removeAttribute('aria-busy') }
}

async function accion(boton: HTMLElement): Promise<void> {
  const ventana = getCurrentWindow()
  switch (boton.dataset.accion) {
    case 'minimizar': return ventana.minimize()
    case 'maximizar': return ventana.toggleMaximize()
    case 'cerrar': return ventana.close()
    case 'cerrar-aviso': return aviso()
    case 'principal': return principal()
    case 'estable': return principal(true)
    case 'elegir': return elegir()
    case 'preparar': return datos?.juego ? preparar(datos.juego) : undefined
    case 'geometria': return prepararGeometria()
    case 'borrar-geometria':
      if (await preguntar('¿Borrar la geometría preparada? El juego volverá a descomprimirla mientras juegas. Texturas, shaders y partidas no se tocan.')) {
        try { await ocupando(boton, invoke('borrar_geometria')); aviso('Geometría borrada.') } catch (error) { aviso(String(error), true) }
        await medirEspacio()
      }
      return
    case 'borrar-vulkan':
      if (await preguntar('¿Borrar la caché de Vulkan? Habrá que preparar otra vez sus shaders. Sus partidas y todo lo de DirectX 12 se quedan.')) {
        try { await ocupando(boton, invoke('borrar_cache_vulkan')); aviso('Caché de Vulkan borrada.') } catch (error) { aviso(String(error), true) }
        await recargar()
        await medirEspacio()
      }
      return
    case 'partidas-vulkan':
      if (await preguntar('¿Copiar tus partidas de DirectX 12 a Vulkan? Las originales no se tocan. Las de Vulkan que se sustituyan quedan guardadas en «saves-before-import».')) {
        try { await ocupando(boton, invoke('copiar_partidas_vulkan')); aviso('Partidas copiadas a Vulkan.') } catch (error) { aviso(String(error), true) }
      }
      return
    case 'si': case 'no': return cerrarDialogo(el<HTMLDialogElement>('dialogo'), boton.dataset.accion)
    case 'carpeta': return void pedir('abrir_carpeta', { cual: boton.dataset.cual })
    case 'registro': return ir('System')
    case 'restablecer':
      if (await preguntar('¿Restablecer todos los ajustes del juego? Antes se guardará una copia de lmb.toml. Las partidas y cachés se conservan.')) {
        if (await pedir<null>('restablecer') !== undefined) { await recargar(); aviso('Ajustes restablecidos.') }
      }
      return
    case 'medir': {
      const id = await ocupando(boton, pedir<string>('empezar_prueba'))
      if (id && datos) {
        midiendo = id
        datos.jugando = true
        desde = Date.now()
        pintar()
        el('pane-Bench').querySelector('button')?.focus()
      }
      return
    }
    case 'cancelar-prueba':
      await pedir('cancelar_prueba')
      return consultar()
    case 'ver-prueba': {
      const id = boton.dataset.id!
      // Una prueba no válida a la vista no puede ser la primera de una comparación.
      const antes = elegidas.filter(x => pruebas.find(p => p.id === x)?.valida)
      elegidas = antes.includes(id) ? antes.filter(x => x !== id) : antes.length === 1 ? [...antes, id] : [id]
      pintarPruebas()
      el('pane-Bench').querySelector<HTMLElement>(`[data-id="${id}"]`)?.focus({ preventScroll: true })
      // Con dos elegidas, a la vista la comparación; con una, el resultado.
      const comparacion = el('pane-Bench').querySelector('.comparacion')
      if (comparacion) comparacion.scrollIntoView({ block: 'start' })
      else el('desliza-Bench').scrollTop = 0
      return
    }
    case 'borrar-prueba':
      if (await preguntar('¿Borrar los resultados y los cuadros de esta prueba?')) {
        await pedir('borrar_prueba', { id: boton.dataset.id })
        await historial()
        el('pane-Bench').querySelector<HTMLElement>('button:not(:disabled)')?.focus({ preventScroll: true })
      }
      return
    case 'compartir': {
      const p = pruebas.find(x => x.id === elegidas[0])
      if (p?.valida) {
        try { await navigator.clipboard.writeText(resumen(p)); aviso('Resumen copiado.') }
        catch { aviso('No se pudo copiar el resumen.', true) }
      }
      return
    }
    case 'copia': {
      const hecha = await ocupando(boton, pedir<boolean>('crear_copia'))
      if (hecha !== undefined) aviso(hecha ? 'Copia creada.' : 'No hay partidas que copiar.')
      return ir('Saves')
    }
    case 'restaurar':
      if (!await preguntar('¿Restaurar esta copia? Antes se guarda una copia de tus partidas actuales.')) return
      try { await ocupando(boton, invoke('restaurar_copia', { id: boton.dataset.id })); aviso('Partidas restauradas.') } catch (error) { aviso(String(error), true) }
      return ir('Saves')
    case 'instalar': {
      const rutas = await open({ multiple: true, title: 'Elige el mod', filters: [{ name: 'Mods', extensions: ['zip', 'dll', 'asi', 'lua', 'luau'] }] })
      if (!rutas?.length) return
      try {
        const fin = await ocupando(boton, invoke<{ nombres: string[]; avisos: string[]; faltaVise: boolean }>('instalar_mods', { rutas }))
        const partes = [fin.nombres.length ? `Instalado: ${fin.nombres.join(', ')}.` : 'No se instaló nada.', ...fin.avisos]
        if (fin.faltaVise) partes.push('Este mod necesita VISE para funcionar.')
        aviso(partes.join(' '), !fin.nombres.length || !!fin.avisos.length || fin.faltaVise)
      } catch (error) { aviso(String(error), true) }
      return ir('Mods')
    }
  }
}

document.addEventListener('click', evento => {
  const b = (evento.target as Element).closest<HTMLElement>('button')
  if (!b) return
  if (b.dataset.accion) void accion(b)
  else if (b.dataset.pagina) void ir(b.dataset.pagina as Pagina)
  else if (b.dataset.seccion) {
    seccion = b.dataset.seccion
    buscar = el<HTMLInputElement>('buscar').value = ''
    marcarSeccion(); nuevasFilas(); entrar(el('filas'), 0, 18)
  }
  else if (b.dataset.preajuste) void guardar('meta.profile', b.dataset.preajuste)
  else if (b.dataset.tema) {
    tema(b.dataset.tema)
    for (const o of document.querySelectorAll<HTMLElement>('[data-tema]')) o.setAttribute('aria-checked', String(o === b))
  }
  else if (b.dataset.vkVolver) void guardarVk(b.dataset.vkVolver, null)
  else if (b.dataset.volver) void guardar(b.dataset.volver, valor(b.dataset.volver)!.defecto)
})
document.addEventListener('input', evento => {
  const campo = evento.target as HTMLInputElement
  if (campo.id === 'buscar') { buscar = campo.value; marcarSeccion(); nuevasFilas() }
  const vk = campo.dataset.vk ? filaVk(campo.dataset.vk) : undefined
  if (vk?.kind === 'slider') campo.nextElementSibling!.textContent = lecturaVk(vk, Number(campo.value))
  else if (campo.type === 'range') campo.nextElementSibling!.textContent = `${campo.value} ${valor(campo.dataset.ajuste!)?.unidad ?? ''}`
})
document.addEventListener('change', evento => {
  const campo = evento.target as HTMLInputElement
  if (campo.dataset.ajuste) void guardar(campo.dataset.ajuste, campo.type === 'checkbox' ? (campo.checked ? 'on' : 'off') : campo.value.trim())
  const vk = campo.dataset.vk ? filaVk(campo.dataset.vk) : undefined
  if (vk) void guardarVk(vk.key, vk.kind === 'switch' ? String(campo.checked) : vk.kind === 'choice' ? vk.options![Number(campo.value)].value : campo.value.trim() || null)
  if (campo.dataset.mod) void pedir('alternar_mod', { id: campo.dataset.mod }).then(() => ir('Mods'))
})
document.addEventListener('toggle', evento => {
  const caja = evento.target as HTMLDetailsElement
  const nombre = caja.dataset?.apartado
  if (!nombre) return
  if (caja.open && !abiertos.has(nombre)) animar(caja.querySelector('.grupo')!, [{ opacity: 0, transform: 'translateY(-8px)' }, { opacity: 1, transform: 'none' }])
  caja.open ? abiertos.add(nombre) : abiertos.delete(nombre)
}, true)
el('app').addEventListener('cancel', e => { e.preventDefault(); cerrarDialogo(el<HTMLDialogElement>('dialogo')) }, true)

window.setInterval(async () => {
  if (midiendo || pagina === 'Bench') await consultar()
  if (!datos?.jugando) return
  if (carga && Date.now() - desde > 3000) {
    const p = await invoke<{ phase?: string; done?: number; total?: number } | null>('progreso').catch(() => null)
    carga = !p || p.phase === 'starting' ? 'Abriendo el juego…'
      : p.total && (p.done ?? 0) < p.total ? `${p.phase === 'prewarm' ? 'Preparando shaders' : 'Cargando shaders'}: ${p.done} de ${p.total}` : ''
  }
  pintarEstado()
}, 1000)

async function empezar(): Promise<void> {
  const estrena = temaInicial()
  montar()
  iniciarVidrio()
  pintar()
  void ir('Play')
  await recargar()
  if (datos?.antivirus) aviso(datos.antivirus, true)
  else if (estrena) aviso('HNTR estrena el aspecto «Cristal». Puedes volver a «Atardecer» en Sistema.')
  await listen<string>('no-cerrar', e => aviso(e.payload, true))
  await listen<Paso>('preparar', e => { paso = e.payload; pintarEstado() })
  await listen<string | null>('preparado', async e => {
    await recargar()
    aviso(e.payload ?? 'Todo listo. Ya puedes jugar.', !!e.payload && !e.payload.startsWith('Preparación en pausa'))
  })
  await listen<{ codigo: number | null; error: string | null }>('fin', async e => {
    carga = ''
    await recargar()
    const { codigo, error } = e.payload
    if (error) aviso('El juego no se pudo abrir: ' + error, true)
    else if (codigo) aviso(`El juego se cerró de forma inesperada (${codigo}). El detalle está en Sistema › Último registro.`, true)
  })
  // Por si algo cambió mientras se conectaban los avisos.
  await recargar()
}

empezar().catch(error => aviso('HNTR no ha podido arrancar. Reinicia la aplicación. ' + String(error), true))
