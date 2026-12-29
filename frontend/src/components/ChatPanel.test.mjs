import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import test from 'node:test'
import { compile, createSSRApp } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { RefreshCw } from '@lucide/vue'
import { conversationHistory } from '../chatStream.js'
import { formatScore } from '../relevance.js'

function subject(chat) {
  const source = readFileSync(new URL('./ChatPanel.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
  const requests = []
  const events = []
  const sandbox = {
    AbortController, conversationHistory,
    ref: (value) => ({ value }), nextTick: async (fn) => fn?.(),
    onBeforeUnmount() {}, defineExpose() {}, defineEmits: () => (...args) => events.push(args),
    api: {
      chat: async (request, options) => {
        requests.push(request)
        if (chat) return chat(request, options)
        options.onEvent('sources', { sources: [{ id: 1, result: { file_id: 10, id: 20 } }] })
        options.onEvent('delta', { text: '答案[1]' })
        options.onEvent('done', { finish_reason: 'stop' })
      },
      getFile: async (id) => ({ id, filename: '手册.pdf' }),
    },
  }
  vm.runInNewContext(`${source}\nglobalThis.subject = { ask, stop, clear, turns, busy, openSource, selectedFile, selectedSlice, retry, stage };`, sandbox)
  return { ...sandbox.subject, requests, events }
}

test('multi-turn chat sends completed history and resets it when scope changes', async () => {
  const s = subject()
  await s.ask({ question: '类型', kbId: 1 })
  await s.ask({ question: '它的优点', kbId: 1 })
  assert.equal(s.requests[1].messages.length, 2)
  assert.equal(s.requests[1].messages[0].content, '类型')
  assert.equal(s.turns.value[1].complete, true)
  await s.ask({ question: '另一个库', kbId: 2 })
  assert.equal(s.requests[2].messages.length, 0)
  assert.equal(s.turns.value.length, 1)
  s.clear()
  assert.equal(s.turns.value.length, 0)
})

test('citations open the real source file at its slice', async () => {
  const s = subject()
  await s.ask({ question: 'q', kbId: 1 })
  await s.openSource(s.turns.value[0].sources[0])
  assert.equal(s.selectedFile.value.id, 10)
  assert.equal(s.selectedSlice.value, 20)
})

test('the reference list shows file and Wiki relevance even if verification fails', async () => {
  const s = subject(async (_, { onEvent }) => {
    onEvent('sources', { sources: [
      { id: 1, result: { file: { filename: '记录.pdf' }, content: '实测', score: 0.864 } },
      { id: 2, result: { wiki: { page: { title: '操作指南' } }, content: '说明', score: 0 } },
      { id: 3, result: { file: { filename: '附录.txt' }, content: '附录' } },
    ] })
    throw new Error('回答未通过来源核验')
  })
  await s.ask({ question: '实测结果如何？', kbId: 1 })
  const template = readFileSync(new URL('./ChatPanel.vue', import.meta.url), 'utf8')
    .match(/<template>([\s\S]*?)<\/template>/)[1]
  const app = createSSRApp({
    render: compile(template),
    setup: () => ({
      turns: s.turns.value, busy: false, notice: '', selectedWiki: null, selectedFile: null,
      sourceError: '', render: () => '', formatScore, RefreshCw,
    }),
  })
  app.component('WikiBrowser', { render: () => null })
  app.component('FileDetail', { render: () => null })
  app.component('IconButton', { render: () => null })
  app.directive('dialog', {})
  const html = await renderToString(app)
  const text = html.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ')
  assert.match(text, /回答未通过来源核验/)
  assert.match(text, /点击资料查看详情/)
  assert.match(text, /\[1\] 原文 记录\.pdf 相关度 86% 实测/)
  assert.match(text, /\[2\] Wiki 操作指南 相关度 0% 说明/)
  assert.match(text, /\[3\] 原文 附录\.txt 附录/)
})

test('stopping preserves partial output but does not mark a turn completed', async () => {
  const s = subject(async (_, { signal, onEvent }) => {
    onEvent('delta', { text: '未完成' })
    await new Promise((resolve, reject) => signal.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))))
  })
  const request = s.ask({ question: 'q', kbId: 1 })
  s.stop()
  await request
  assert.equal(s.turns.value[0].answer, '未完成')
  assert.equal(s.turns.value[0].stopped, true)
  assert.equal(s.turns.value[0].complete, false)
  assert.equal(s.busy.value, false)
})

test('clearing a running conversation ignores stale output', async () => {
  let finish
  const s = subject(async (_, { onEvent }) => {
    await new Promise((resolve) => { finish = resolve })
    onEvent('delta', { text: 'stale' })
    onEvent('done', { finish_reason: 'stop' })
  })
  const request = s.ask({ question: 'q', kbId: 1 })
  s.clear()
  finish()
  await request
  assert.equal(s.turns.value.length, 0)
  assert.equal(s.busy.value, false)
})


test('repeated searches retain citation targets and report the current stage', async () => {
  const s = subject(async (_, { onEvent }) => {
    onEvent('status', { stage: 'searching' })
    assert.equal(s.stage.value, '正在检索知识…')
    onEvent('sources', { sources: [{ id: 1, result: { file_id: 10, id: 20 } }] })
    onEvent('delta', { text: '第一条[1]' })
    assert.equal(s.stage.value, '正在生成回答…')
    onEvent('status', { stage: 'thinking' })
    assert.equal(s.stage.value, '正在思考…')
    onEvent('sources', { sources: [{ id: 1, result: { file_id: 10, id: 20 } }, { id: 2, result: { file_id: 11, id: 21 } }] })
    onEvent('done', { finish_reason: 'stop' })
  })
  await s.ask({ question: 'q', kbId: 1 })
  await s.openSource(s.turns.value[0].sources[0])
  assert.equal(s.selectedSlice.value, 20)
  assert.equal(s.turns.value[0].sources.length, 2)
})

test('regeneration replaces only the latest turn and excludes its old answer from history', async () => {
  const s = subject()
  await s.ask({ question: 'first', kbId: 1 })
  await s.ask({ question: 'second', kbId: 1 })
  await s.retry(s.turns.value[0])
  assert.equal(s.requests.length, 2)
  const previous = s.turns.value[1]
  await s.retry(previous)
  await s.retry(previous)
  assert.equal(s.requests.length, 3)
  assert.equal(s.requests[2].question, 'second')
  assert.equal(s.requests[2].messages.length, 2)
  assert.equal(s.turns.value.length, 2)
})
