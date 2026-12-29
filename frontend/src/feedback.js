import { reactive, ref } from 'vue'

let toastSeq = 0
export const toasts = reactive([])

export function dismissToast(id) {
  const index = toasts.findIndex((item) => item.id === id)
  if (index !== -1) toasts.splice(index, 1)
}

export function notify(message, type = 'info', duration = 3600) {
  if (!message) return null
  const id = ++toastSeq
  toasts.push({ id, message: String(message), type })
  if (toasts.length > 5) toasts.shift()
  if (duration > 0 && typeof setTimeout === 'function') {
    setTimeout(() => dismissToast(id), duration)
  }
  return id
}

export const toast = {
  info: (message, duration) => notify(message, 'info', duration),
  success: (message, duration) => notify(message, 'success', duration),
  warning: (message, duration = 4500) => notify(message, 'warning', duration),
  error: (message, duration = 5000) => notify(message, 'error', duration),
}

export const activeConfirm = ref(null)
const confirmQueue = []

function pumpConfirmQueue() {
  if (activeConfirm.value || confirmQueue.length === 0) return
  activeConfirm.value = confirmQueue.shift()
}

export function confirmDialog(options) {
  const normalized =
    typeof options === 'string' ? { message: options } : options || {}
  return new Promise((resolve) => {
    confirmQueue.push({
      title: normalized.title || '确认操作',
      message: normalized.message || '',
      confirmText: normalized.confirmText || '确认',
      cancelText: normalized.cancelText || '取消',
      danger: Boolean(normalized.danger),
      resolve,
    })
    pumpConfirmQueue()
  })
}

export function resolveConfirm(accepted) {
  const current = activeConfirm.value
  if (!current) return
  activeConfirm.value = null
  current.resolve(Boolean(accepted))
  pumpConfirmQueue()
}
