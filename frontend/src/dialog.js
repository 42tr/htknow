// Modal focus trap, body scroll lock, stacking order, and accessible <details> menu helper.
let openDialogs = 0
let savedBodyOverflow = ''
let modalStackZ = 60

export function nextModalZIndex() {
  modalStackZ += 2
  return modalStackZ
}

function lockScroll() {
  if (typeof document === 'undefined') return
  if (openDialogs === 0) {
    savedBodyOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
  }
  openDialogs += 1
}

function unlockScroll() {
  if (typeof document === 'undefined') return
  openDialogs = Math.max(0, openDialogs - 1)
  if (openDialogs === 0) {
    document.body.style.overflow = savedBodyOverflow
    modalStackZ = 60
  }
}

// Keep keyboard focus within a modal and restore it when the modal closes.
export const vDialog = {
  mounted(el) {
    lockScroll()
    const previous = document.activeElement
    const controls = () =>
      [
        ...el.querySelectorAll(
          'button:not(:disabled), a[href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), summary, [tabindex="0"]',
        ),
      ].filter((item) => item.getClientRects().length)
    const handleKey = (event) => {
      if (event.key !== 'Tab') return
      const items = controls()
      if (!items.length) {
        event.preventDefault()
        el.focus()
        return
      }
      const first = items[0],
        last = items.at(-1)
      if (event.shiftKey && (document.activeElement === first || document.activeElement === el)) {
        event.preventDefault()
        last.focus()
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault()
        first.focus()
      }
    }
    // Removing or disabling an action (e.g. after saving) can leave Escape and Tab on the body.
    const keepFocus = (event) => {
      if (event.relatedTarget) return
      queueMicrotask(() => {
        if (el.isConnected && document.activeElement === document.body) {
          el.focus({ preventScroll: true })
        }
      })
    }
    el.tabIndex = -1
    el.addEventListener('focusout', keepFocus)
    el.addEventListener('keydown', handleKey)
    // Accept keyboard input as soon as the opening transition starts.
    const initialFocus = controls()[0] || el
    initialFocus.focus({ preventScroll: true })
    el._dialogCleanup = () => {
      el.removeEventListener('keydown', handleKey)
      el.removeEventListener('focusout', keepFocus)
      unlockScroll()
      if (previous?.isConnected) previous.focus()
    }
  },
  unmounted(el) {
    el._dialogCleanup?.()
  },
}

// Make native <details> dropdown menus auto-close on outside click, Escape, or when another menu opens.
const openMenus = new Set()

function handleDocumentPointerDown(event) {
  for (const menu of [...openMenus]) {
    if (!menu.isConnected || !menu.open) {
      openMenus.delete(menu)
      continue
    }
    if (!menu.contains(event.target)) {
      menu.open = false
      openMenus.delete(menu)
    }
  }
}

function handleDocumentKeydown(event) {
  if (event.key !== 'Escape' || openMenus.size === 0) return
  for (const menu of [...openMenus]) {
    menu.open = false
    menu.querySelector('summary')?.focus()
    openMenus.delete(menu)
  }
}

let menuListenersBound = false
function ensureMenuListeners() {
  if (menuListenersBound || typeof document === 'undefined') return
  menuListenersBound = true
  document.addEventListener('pointerdown', handleDocumentPointerDown, true)
  document.addEventListener('keydown', handleDocumentKeydown)
}

export const vMenu = {
  mounted(el) {
    ensureMenuListeners()
    const onToggle = () => {
      if (el.open) {
        for (const other of [...openMenus]) {
          if (other !== el) {
            other.open = false
            openMenus.delete(other)
          }
        }
        openMenus.add(el)
      } else {
        openMenus.delete(el)
      }
    }
    el.addEventListener('toggle', onToggle)
    el._menuCleanup = () => {
      el.removeEventListener('toggle', onToggle)
      openMenus.delete(el)
    }
  },
  unmounted(el) {
    el._menuCleanup?.()
  },
}
