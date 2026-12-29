// Standalone viewers and API docs share the main app's stored theme.
function syncViewerTheme() {
  let theme = 'dark'
  try {
    if (localStorage.getItem('htknow.theme') === 'light') theme = 'light'
  } catch { /* Embedded viewers can have restricted storage. */ }
  document.documentElement.dataset.theme = theme
}
syncViewerTheme()
window.addEventListener('storage', syncViewerTheme)
