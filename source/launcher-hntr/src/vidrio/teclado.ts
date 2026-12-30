// Flechas, Inicio y Fin dentro de pestañas, grupos de opciones y tarjetas. Un grupo, una parada de tabulador.
const GRUPOS = '[role="tablist"], [role="radiogroup"], .preajustes'
const OPCIONES = '[role="tab"], [role="radio"], .preajuste'

export function repartirTabulador(grupo: Element): void {
  const opciones = [...grupo.querySelectorAll<HTMLButtonElement>(OPCIONES)]
  const elegida = opciones.find(o => o.matches('[aria-selected="true"], [aria-checked="true"], [aria-pressed="true"]')) ?? opciones[0]
  for (const o of opciones) o.tabIndex = o === elegida ? 0 : -1
}

export function flechas(): void {
  document.addEventListener('keydown', e => {
    const actual = (e.target as Element).closest?.<HTMLElement>(OPCIONES)
    const grupo = actual?.closest(GRUPOS)
    if (!actual || !grupo || e.altKey || e.ctrlKey || e.metaKey) return
    const opciones = [...grupo.querySelectorAll<HTMLButtonElement>(OPCIONES)].filter(o => !o.disabled)
    const i = opciones.indexOf(actual as HTMLButtonElement)
    const paso = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0
    const a = e.key === 'Home' ? 0 : e.key === 'End' ? opciones.length - 1 : paso ? (i + paso + opciones.length) % opciones.length : -1
    if (a < 0) return
    e.preventDefault()
    for (const o of opciones) o.tabIndex = o === opciones[a] ? 0 : -1
    opciones[a].focus()
    // Un preajuste sobrescribe ajustes: con las flechas solo se enfoca, se aplica con Intro.
    if (!opciones[a].classList.contains('preajuste')) opciones[a].click()
  })
}
