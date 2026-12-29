import assert from 'node:assert/strict'
import test from 'node:test'
import { coreGraph, graphText, neighborPage, neighborsOf } from './graphView.js'
import { edgePath, layoutGraph, placeLabels } from './graphLayout.js'

const entities = count => Array.from({ length: count }, (_, id) => ({ id, name: '主题' + id }))
const asLinks = (nodes, pairs) => pairs.map(([a, b], id) => ({ id, source: nodes[a], target: nodes[b] }))

test('home and explorer rank distinct neighbors consistently and keep only real edges', () => {
  const nodes = entities(90)
  const pairs = [[7, 8], [8, 7], [7, 8], [8, 9], [7, 10], [21, 21]]
  for (let i = 0; i < 12; i++) pairs.push([20, i + 30])
  for (let i = 0; i < 18; i++) pairs.push([30 + i % 3, i + 42])
  const links = asLinks(nodes, pairs)
  const raw = pairs.map(([source_id, target_id], id) => ({ id, source_id, target_id }))
  const home = coreGraph(nodes, raw, 12)
  const kb = coreGraph([...nodes].reverse(), [...links].reverse())
  assert.equal(kb.nodes.length, 18)
  assert.equal(home.nodes.length, 12)
  assert.deepEqual(home.nodes, kb.nodes.slice(0, 12))
  assert.deepEqual(home.nodes.slice(0, 4).map(n => n.id), [20, 30, 31, 32])
  for (const node of kb.nodes) {
    assert.ok(kb.edges.some(e => e.source === node || e.target === node))
  }
  assert.deepEqual(kb.edges, [...links].reverse().filter(e => kb.nodes.includes(e.source) && kb.nodes.includes(e.target)))
  const layout = layoutGraph(kb.nodes, kb.edges, 1200, 600, null, true)
  assert.deepEqual(layout.slice(0, 4).map(p => p.node), home.nodes.slice(0, 4))
})

test('same names, isolated entities and repeated sources never merge identifiers or inflate rank', () => {
  const nodes = entities(8)
  nodes[1].name = nodes[3].name
  const links = asLinks(nodes, [[0, 1], [1, 0], [0, 1], [2, 3], [2, 4], [4, 1]])
  const core = coreGraph(nodes, links)
  assert.equal(core.nodes[0].id, 1)
  assert.equal(core.nodes.length, 5)
  assert.deepEqual(core.edges, links)
  assert.deepEqual(coreGraph(nodes, [], 3), { nodes: nodes.slice(0, 3), edges: [] })
  assert.deepEqual(coreGraph([], []), { nodes: [], edges: [] })
  const pairs = asLinks(nodes, [[0, 1], [2, 3], [4, 5]])
  assert.equal(coreGraph(nodes, pairs, 5).nodes.length, 4)
})

test('focus pages keep parallel and reversed evidence together, without unrelated branches', () => {
  const nodes = entities(7)
  const links = asLinks(nodes, [[0, 1], [2, 0], [0, 3], [0, 4], [1, 0], [3, 0], [0, 0], [2, 6]])
  const focus = neighborsOf(nodes[0], links)
  assert.deepEqual(focus.nodes, nodes.slice(0, 5))
  assert.equal(neighborPage(focus, 0, 12), focus)
  assert.deepEqual(neighborPage(focus, 0, 2).edges.map(e => e.id), [0, 1, 4, 6])
  assert.deepEqual(neighborPage(focus, 1, 2).edges.map(e => e.id), [2, 3, 5])
  const two = layoutGraph(nodes.slice(0, 2), [links[0]], 310, 270, 1)
  assert.equal(two[0].id, 1)
  assert.ok(two[0].primary)
})

test('focused relationship names and node captions fit desktop and phone canvases', () => {
  for (const [width, height, count] of [[974, 523, 12], [372, 311, 6], [302, 213, 4]]) {
    const nodes = entities(count + 1)
    const edges = asLinks(nodes, nodes.slice(1).map((n, i) => i % 2 ? [n.id, 0] : [0, n.id]))
    const points = layoutGraph(nodes, edges, width, height, 0)
    for (const p of points) Object.assign(p, { textWidth: width < 500 ? 68 : 96, px: width < 500 ? 13 : 18, inside: p.primary })
    const paths = edges.map(edge => ({ ...edgePath(points[edge.source.id], points[edge.target.id]), edge, textWidth: 44 }))
    placeLabels(points, paths, width, height, 0, true)
    assert.equal(points.filter(p => p.label).length, count)
    assert.equal(paths.filter(p => p.label).length, count)
  }
})

test('short titles stay intact and longer Chinese or mixed titles use the available second line', () => {
  assert.deepEqual(graphText('Orbit', 4.75), ['Orbit'])
  assert.deepEqual(graphText('知识库工具集', 4.75), ['知识库', '工具集'])
  assert.deepEqual(graphText('设计 Studio', 4.75), ['设计', 'Studio'])
  assert.deepEqual(graphText('文档检索与知识图谱', 4), ['文档检索', '与知识…'])
})
