import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import test from 'node:test'

// Exercise the component's actual data-loading code without a browser or canvas renderer.
function component(api = {}) {
  const source = readFileSync(new URL('./GraphVisualization.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
  const sandbox = {
    api, console, AbortController, Math, Set, Map,
    ref: value => ({ value }), computed: get => ({ get value() { return get() } }),
    defineProps: spec => Object.fromEntries(Object.entries(spec).map(([key, value]) => [key, value.default])),
    defineEmits: () => () => {},
    watch() {}, onMounted() {}, onBeforeUnmount() {},
  }
  vm.runInNewContext(source + `
    globalThis.subject = {
      mergeSubgraph, loadGraphData, expandNode, allNodes, allEdges, truncated, loadError, loading,
      selectedEntityTypes, selectedRelationTypes, searchQuery, nodes, edges, clearFilters,
      selectEdge, edgeEvidence, evidenceLoading,
    }
  `, sandbox)
  return sandbox.subject
}
const node = id => ({ id, name: `实体${id}`, entity_type: '概念' })
const edge = (id, source, target, type = '相关') => ({ id, source_id: source, target_id: target, relation_type: type })

test('preserves directed parallel relations and distinct document evidence', () => {
  const c = component()
  c.mergeSubgraph({ nodes: [node(1), node(2)], matched_ids: [1], truncated: false,
    edges: [edge(1, 1, 2, '负责'), edge(2, 2, 1, '依赖'), edge(3, 1, 2, '管理'), edge(4, 1, 2, '负责')] }, true)
  assert.equal(c.allEdges.value.length, 4)
  assert.equal(c.allEdges.value[1].source.id, 2)
  assert.equal(c.allEdges.value[1].target.id, 1)
  const bends = c.allEdges.value.map(e => e.source.id === 1 ? e.curve : -e.curve)
  assert.equal(new Set(bends).size, 4)
  const original = c.allNodes.value
  c.mergeSubgraph({ nodes: [node(1), node(2)], matched_ids: [1], truncated: false, edges: [edge(1, 1, 2, '负责')] })
  assert.equal(c.allEdges.value.length, 4)
  assert.equal(c.allNodes.value, original)
})

test('search and type filters keep only relationships with two visible endpoints', () => {
  const c = component()
  c.mergeSubgraph({
    nodes: [node(1), node(2), { ...node(3), entity_type: '技术' }], matched_ids: [1], truncated: false,
    edges: [edge(1, 1, 2), edge(2, 1, 3, '使用'), edge(3, 2, 1, '使用')],
  }, true)
  c.selectedEntityTypes.value = ['概念']
  assert.equal(c.nodes.value.length, 2)
  assert.equal(c.edges.value.length, 2)
  c.selectedRelationTypes.value = ['使用']
  assert.equal(c.edges.value.length, 1)
  assert.equal(c.edges.value[0].id, 3)
  c.searchQuery.value = ' 实体1 '
  assert.equal(c.nodes.value.length, 1)
  assert.equal(c.edges.value.length, 0)
  c.clearFilters()
  assert.equal(c.edges.value.length, 3)
})

test('a late response cannot replace the evidence for a reselected link', async () => {
  const pending = []
  const c = component({ getEdgeEvidence: () => new Promise(resolve => pending.push(resolve)) })
  const first = c.selectEdge({ id: 1 })
  const second = c.selectEdge({ id: 2 })
  const last = c.selectEdge({ id: 1 })
  pending[2]([{ context: '最新来源' }])
  await last
  pending[0]([{ context: '上一次请求' }])
  pending[1]([])
  await Promise.all([first, second])
  assert.equal(c.edgeEvidence.value[0].context, '最新来源')
  assert.equal(c.evidenceLoading.value, false)
})

test('limits the accumulated graph and never retains dangling edges', () => {
  const c = component()
  c.mergeSubgraph({ nodes: Array.from({ length: 250 }, (_, i) => node(i + 1)), matched_ids: [], truncated: false,
    edges: Array.from({ length: 500 }, (_, i) => edge(i + 1, 1, i % 249 + 2)) }, true)
  assert.equal(c.allNodes.value.length, 200)
  assert.ok(c.allEdges.value.length <= 400)
  const ids = new Set(c.allNodes.value.map(n => n.id))
  assert.ok(c.allEdges.value.every(e => ids.has(e.source.id) && ids.has(e.target.id)))
  assert.equal(c.truncated.value, true)
})

test('one subgraph request per load and late responses cannot overwrite a new scope', async () => {
  const requests = []
  const c = component({ getSubgraph: () => new Promise(resolve => requests.push(resolve)) })
  const first = c.loadGraphData()
  const second = c.loadGraphData()
  assert.equal(requests.length, 2)
  requests[1]({ nodes: [node(2)], matched_ids: [2], edges: [], truncated: false })
  await second
  requests[0]({ nodes: [node(1)], matched_ids: [1], edges: [], truncated: false })
  await first
  assert.equal(c.allNodes.value.length, 1)
  assert.equal(c.allNodes.value[0].id, 2)
  assert.equal(c.loading.value, false)
})
