import { beforeEach, describe, expect, it, vi } from 'vitest'
import { applyTheme, loadTheme, parseTheme, saveTheme } from './theme'

function memoryStorage(initial: string | null = null): Storage {
  let value = initial
  return {
    get length() {
      return value === null ? 0 : 1
    },
    clear: vi.fn(),
    getItem: vi.fn(() => value),
    key: vi.fn(() => null),
    removeItem: vi.fn(() => {
      value = null
    }),
    setItem: vi.fn((_key: string, next: string) => {
      value = next
    }),
  }
}

describe('theme', () => {
  beforeEach(() => {
    document.documentElement.className = ''
    document.documentElement.removeAttribute('data-theme')
  })

  it('accepts only known themes', () => {
    expect(parseTheme('light')).toBe('light')
    expect(parseTheme('dark')).toBe('dark')
    expect(parseTheme('sepia')).toBeNull()
    expect(parseTheme(null)).toBeNull()
  })

  it('reads a stored theme and falls back to dark', () => {
    expect(loadTheme(memoryStorage('light'))).toBe('light')
    expect(loadTheme(memoryStorage('invalid'))).toBe('dark')
    expect(loadTheme(memoryStorage())).toBe('dark')
  })

  it('writes the selected theme to storage', () => {
    const storage = memoryStorage()

    saveTheme('light', storage)

    expect(storage.setItem).toHaveBeenCalledWith('aqb-next.theme', 'light')
  })

  it('applies the dark class and data attribute consistently', () => {
    applyTheme('dark')
    expect(document.documentElement).toHaveClass('dark')
    expect(document.documentElement.dataset.theme).toBe('dark')

    applyTheme('light')
    expect(document.documentElement).not.toHaveClass('dark')
    expect(document.documentElement.dataset.theme).toBe('light')
  })
})
