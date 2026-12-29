import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import test from 'node:test'
import { coreGraph, neighborsOf, neighborPage } from '../graphView.js'

// Exercise the component's actual data-loading code without a browser or canvas renderer.
function component(api = {}) {
  const source = readFileSync(new URL('./GraphVisualization.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
  const sandbox = {
    api, console, AbortController, Math, Set, Map, coreGraph, neighborsOf, neighborPage,
    ref: value => ({ value }), computed: get => ({ get value() { return get() } }),
    defineProps: spec => Object.fromEntries(Object.entries(spec).map(([key, value]) => [key, value.default])),
    defineEmits: () => () => {},
    watch() {}, onMounted() {}, onBeforeUnmount() {},
  }
  vm.runInNewContext(source + `
    globalThis.subject = {
      mergeSubgraph, loadGraphData, expandNode, allNodes, allEdges, truncated, loadError, loading,
      selectedEntityTypes, selectedRelationTypes, searchQuery, nodes, edges, clearFilters,
      selectEdge, edgeEvidence, evidenceLoading, selectNode, clearSelection, changeView,
      visible, focused, overview, labelsVisible, toggleLabels, pages, page, canvas,
    }
  `, sandbox)
  return sandbox.subject
}
const node = id => ({ id, name: `实体${id}`, entity_type: '概念' })
const edge = (id, source, target, type = '相关') => ({ id, source_id: source, target_id: target, relation_type: type })

test('large graphs open on real branches and retain the full collection for search and focus', async () => {
  let requests = 0
  const c = component({
    getSubgraph() { requests++ },
    getEdgeEvidence: async id => [{ context: '证据' + id }],
  })
  const nodes = Array.from({ length: 184 }, (_, i) => node(i + 1))
  const edges = Array.from({ length: 137 }, (_, i) => edge(i + 1, i + 1, i + 2))
  c.mergeSubgraph({ nodes, edges, matched_ids: nodes.map(n => n.id), truncated: false }, true)
  assert.equal(c.visible.value.nodes.length, 18)
  assert.equal(c.labelsVisible.value, false)
  c.toggleLabels()
  c.toggleLabels()
  c.changeView(true)
  assert.equal(c.visible.value.nodes.length, 184)
  assert.equal(c.visible.value.edges.length, 137)
  c.changeView(false)
  c.searchQuery.value = '实体121'
  assert.equal(c.visible.value.nodes.length, 1)
  c.selectNode(c.visible.value.nodes[0])
  assert.equal(c.labelsVisible.value, true)
  assert.equal(c.visible.value.nodes.length, 3)
  assert.equal(c.visible.value.edges.length, 2)
  await c.selectEdge(c.visible.value.edges[0], true)
  assert.equal(c.edgeEvidence.value[0].context, '证据120')
  assert.equal(c.focused.value.nodes.length, 3)
  c.clearSelection()
  assert.equal(c.searchQuery.value, '实体121')
  assert.equal(c.visible.value.nodes.length, 1)
  assert.equal(c.labelsVisible.value, false)
  c.searchQuery.value = '实体184'
  c.selectNode(c.visible.value.nodes[0])
  assert.equal(c.focused.value, null)
  assert.equal(c.visible.value.nodes[0].id, 184)
  assert.equal(requests, 0)
})

test('relation filters exclude unrelated entities and focus honors filters across pages', () => {
  const c = component()
  const nodes = Array.from({ length: 42 }, (_, i) => node(i + 1))
  const edges = Array.from({ length: 14 }, (_, i) => edge(i, 1, i + 2, i < 12 ? '使用' : '创建'))
  c.mergeSubgraph({ nodes, edges, matched_ids: [], truncated: false }, true)
  c.selectedRelationTypes.value = ['使用']
  assert.equal(c.visible.value.nodes.length, 13)
  c.canvas.value = { neighborLimit: 6 }
  c.selectNode(c.visible.value.nodes[0])
  assert.equal(c.pages.value, 2)
  const first = c.visible.value
  c.page.value = 1
  const second = c.visible.value
  assert.equal(second.nodes.length, 7)
  assert.equal(second.nodes[0].id, 1)
  const shown = new Set([...first.edges, ...second.edges])
  assert.equal(shown.size, 12)
  assert.ok([...shown].every(e => e.type === '使用'))
})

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
