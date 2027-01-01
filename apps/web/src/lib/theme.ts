export type Theme = 'light' | 'dark'

export const THEME_STORAGE_KEY = 'aqb-next.theme'
export const DEFAULT_THEME: Theme = 'dark'

export function parseTheme(value: string | null): Theme | null {
  return value === 'light' || value === 'dark' ? value : null
}

export function loadTheme(
  storage: Pick<Storage, 'getItem'> = window.localStorage,
): Theme {
  try {
    return parseTheme(storage.getItem(THEME_STORAGE_KEY)) ?? DEFAULT_THEME
  } catch {
    return DEFAULT_THEME
  }
}

export function saveTheme(
  theme: Theme,
  storage: Pick<Storage, 'setItem'> = window.localStorage,
): void {
  try {
    storage.setItem(THEME_STORAGE_KEY, theme)
  } catch {
    // Storage can be unavailable in a locked-down WebView; the live theme still works.
  }
}

export function applyTheme(
  theme: Theme,
  root: HTMLElement = document.documentElement,
): void {
  root.classList.toggle('dark', theme === 'dark')
  root.dataset.theme = theme
  root.style.colorScheme = theme
}

export function initializeTheme(
  storage: Pick<Storage, 'getItem'> = window.localStorage,
  root: HTMLElement = document.documentElement,
): Theme {
  const theme = loadTheme(storage)
  applyTheme(theme, root)
  return theme
}
