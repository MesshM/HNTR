import { test } from 'node:test'
import assert from 'node:assert/strict'
import { diferencia, resumen, vista } from './src/rendimiento.ts'

const total = { media_fps: 50, bajo1_fps: 35, mostrados_fps: 100 }
const p = {
  id: '20260101-101010', inicio: '2026-01-01T10:10:10Z', valida: true, ruta: 'hntr_completo_v1',
  version_hntr: 'C:/Users/privado', ajustes: {}, total,
  escenas: [{ ...total, nombre: 'privado', gpu_pct: 93, cpu_pct: 50 }]
}
const html = (...lista) => vista(String, () => '', lista, lista.map(x => x.id), '')

test('Igual exige ambas diferencias estrictamente menores', () => {
  assert.equal(diferencia(total, { media_fps: 49.51, bajo1_fps: 34.1 }), 'Igual')
  assert.notEqual(diferencia(total, { ...total, media_fps: 50.5 }), 'Igual')
  assert.notEqual(diferencia(total, { ...total, bajo1_fps: 34 }), 'Igual')
})

test('El texto solo usa etiquetas fijas y números', () => {
  assert.doesNotMatch(resumen(p), /privado|Users|\//)
  assert.match(resumen(p), /50 FPS reales/)
  assert.match(resumen(p), /100 FPS mostrados/)
})

test('Diagnóstico solo con ambas lecturas y sin comparar rutas distintas', () => {
  assert.match(html(p), /«privado»: ahí manda la gráfica/)
  const otra = { ...p, id: '20260102-101010', ruta: 'otra' }
  assert.doesNotMatch(html(p, otra), /Segunda menos primera/)
  const con = gpu_pct => html({ ...p, escenas: [{ ...p.escenas[0], gpu_pct }] })
  assert.match(con(92), /ahí manda el procesador/)
  assert.doesNotMatch(con(null), /ahí manda/)
  assert.match(html({ id: p.id, valida: false, motivo: 'Cortada' }), /No válida<\/strong><span>Cortada/)
})

test('Una prueba sin resultado se nombra por la fecha de su carpeta', () => {
  const salida = html({ id: '20261227-181500', valida: false, motivo: 'Cortada' })
  assert.match(salida, /27\/12\/26/)
  assert.doesNotMatch(salida, /UTC|<strong>20261227/)
})
