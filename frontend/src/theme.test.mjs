import test from 'node:test'
import assert from 'node:assert/strict'

test('theme applies dark/light dataset, updates theme-color meta, and persists', async (t) => {
  const storage = new Map()
  const metaAttrs = {}
  const docEl = { dataset: {} }
  globalThis.window = {
    localStorage: {
      getItem: (k) => storage.get(k) ?? null,
      setItem: (k, v) => storage.set(k, v),
    },
  }
  globalThis.document = {
    documentElement: docEl,
    createElement: () => ({}),
    querySelector: () => ({
      setAttribute: (name, value) => {
        metaAttrs[name] = value
      },
    }),
  }
  t.after(() => {
    delete globalThis.window
    delete globalThis.document
  })

  const { theme, applyTheme, toggleTheme } = await import('./theme.js?case=toggle')
  assert.equal(theme.value, 'light')

  applyTheme('dark')
  assert.equal(theme.value, 'dark')
  assert.equal(docEl.dataset.theme, 'dark')
  assert.equal(metaAttrs.content, '#0f172a')
  assert.equal(storage.get('htknow.theme'), 'dark')

  toggleTheme()
  assert.equal(theme.value, 'light')
  assert.equal(docEl.dataset.theme, 'light')
  assert.equal(metaAttrs.content, '#3567dd')
  assert.equal(storage.get('htknow.theme'), 'light')
})
