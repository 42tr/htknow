import test from 'node:test'
import assert from 'node:assert/strict'
import {
  activeConfirm,
  confirmDialog,
  dismissToast,
  notify,
  resolveConfirm,
  toast,
  toasts,
} from './feedback.js'

test('toast queues notifications, enforces cap, and supports dismissal', () => {
  toasts.splice(0, toasts.length)
  const ids = []
  for (let i = 1; i <= 6; i++) {
    ids.push(notify(`消息 ${i}`, 'info', 0))
  }
  assert.equal(toasts.length, 5)
  assert.equal(toasts[0].message, '消息 2')
  assert.equal(toasts[4].message, '消息 6')

  dismissToast(ids[1])
  assert.equal(toasts.length, 4)
  assert.equal(toasts[0].message, '消息 3')

  const errId = toast.error('发生错误', 0)
  assert.equal(toasts.at(-1).type, 'error')
  dismissToast(errId)
  toasts.splice(0, toasts.length)
})

test('confirmDialog serializes concurrent prompts and resolves user choice', async () => {
  const first = confirmDialog({
    title: '删除文件',
    message: '确定删除？',
    confirmText: '删除',
    danger: true,
  })
  const second = confirmDialog('确认继续？')

  assert.equal(activeConfirm.value.title, '删除文件')
  assert.equal(activeConfirm.value.danger, true)

  resolveConfirm(true)
  assert.equal(await first, true)

  assert.equal(activeConfirm.value.title, '确认操作')
  assert.equal(activeConfirm.value.message, '确认继续？')

  resolveConfirm(false)
  assert.equal(await second, false)
  assert.equal(activeConfirm.value, null)
})
