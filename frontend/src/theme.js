import { ref } from 'vue'

const THEME_KEY = 'htknow.theme'

function readStoredTheme() {
  try {
    const val = window.localStorage?.getItem(THEME_KEY)
    if (val === 'light' || val === 'dark') return val
  } catch {}
  try {
    if (window.matchMedia?.('(prefers-color-scheme: dark)').matches) return 'dark'
  } catch {}
  return 'light'
}

export const theme = ref(readStoredTheme())

export function applyTheme(mode) {
  const next = mode === 'dark' ? 'dark' : 'light'
  theme.value = next
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.theme = next
    const meta = document.querySelector('meta[name="theme-color"]')
    if (meta) meta.setAttribute('content', next === 'dark' ? '#0f172a' : '#3567dd')
  }
  try {
    window.localStorage?.setItem(THEME_KEY, next)
  } catch {}
  return next
}

export function toggleTheme() {
  return applyTheme(theme.value === 'dark' ? 'light' : 'dark')
}

export function initTheme() {
  return applyTheme(theme.value)
}
