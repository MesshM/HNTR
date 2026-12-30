// Buscador en cápsula: recogido en reposo, crece al enfocarlo y trae su botón de borrar.
import { icons } from '../icons'

export function buscador(campo: HTMLInputElement): void {
  const marco = campo.parentElement!
  if (marco.querySelector('.buscar-borrar')) return
  marco.classList.add('buscador')
  marco.insertAdjacentHTML('afterbegin', icons.search)
  marco.insertAdjacentHTML('beforeend', `<button type="button" class="buscar-borrar" aria-label="Borrar la búsqueda">${icons.close}</button>`)
  const borrar = marco.querySelector<HTMLButtonElement>('.buscar-borrar')!
  const vaciar = () => {
    campo.value = ''
    campo.dispatchEvent(new Event('input', { bubbles: true }))
    campo.focus()
  }
  borrar.addEventListener('pointerdown', e => e.preventDefault())
  borrar.addEventListener('click', vaciar)
  campo.addEventListener('keydown', e => { if (e.key === 'Escape' && campo.value) { e.preventDefault(); vaciar() } })
}
