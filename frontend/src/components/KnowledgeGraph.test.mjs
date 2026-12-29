import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import test from 'node:test'
import { ref, computed, watch, effectScope, reactive, nextTick } from 'vue'

test('graph size follows the active scope and falls back to an expandable subgraph when stats fail', async () => {
  const source = readFileSync(new URL('./KnowledgeGraph.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
  const props = reactive({ kbId: 1 })
  const pending = []
  const api = {
    getGraphStats: (...args) => new Promise((resolve, reject) => pending.push({ resolve, reject, signal: args.at(-1) })),
    searchEntities: async () => [],
  }
  const scope = effectScope()
  const sandbox = { api, AbortController, ref, computed, watch, defineProps: () => props, defineEmits: () => {} }
  const limit = scope.run(() => vm.runInNewContext(source + '\n;graphLimit', sandbox))
  const settle = () => new Promise(resolve => setImmediate(resolve))
  pending[0].resolve({ node_count: 184 })
  await settle()
  assert.equal(limit.value, 200)
  props.kbId = 2
  await nextTick()
  assert.equal(limit.value, null)
  props.kbId = 3
  await nextTick()
  assert.ok(pending[1].signal.aborted)
  pending[2].resolve({ node_count: 250 })
  pending[1].resolve({ node_count: 12 })
  await settle()
  assert.equal(limit.value, 100)
  props.kbId = 4
  await nextTick()
  pending[3].reject(new Error('统计暂不可用'))
  await settle()
  assert.equal(limit.value, 100)
  scope.stop()
})

test('graph list ignores late results after a filter change, scope change or close', async () => {
  const source = readFileSync(new URL('./KnowledgeGraph.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
  const props = reactive({ fileId: 1 })
  const pending = []
  const api = {
    getGraphStats: async () => ({}),
    searchEntities: (...args) => new Promise(resolve => pending.push({ resolve, signal: args.at(-1) })),
  }
  const sandbox = { api, AbortController, ref, computed, watch, defineProps: () => props, defineEmits: () => {} }
  const scope = effectScope()
  const graph = scope.run(() => vm.runInNewContext(source + '\n;({ entities, loadEntities, loading })', sandbox))
  const filtered = graph.loadEntities()
  assert.ok(pending[0].signal.aborted)
  pending[1].resolve([{ id: 2 }])
  await filtered
  pending[0].resolve([{ id: 1 }])
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(graph.entities.value[0].id, 2)
  props.fileId = 3
  await nextTick()
  assert.equal(graph.entities.value.length, 0)
  assert.equal(graph.loading.value, true)
  scope.stop()
  assert.ok(pending[2].signal.aborted)
  pending[2].resolve([{ id: 3 }])
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(graph.entities.value.length, 0)
})
