import assert from 'node:assert/strict'
import test from 'node:test'
import {
  layoutGraph, edgePath, linkBend, pointOnEdge, placeLabels, topicAnchors, topicRadius, topicRegion,
} from './graphLayout.js'
import { entityColor, entityLabel, relationLabel, topicColors } from './graphTypes.js'

const makeNodes = n => Array.from({ length: n }, (_, id) => ({ id, name: '实体' + id }))

test('homepage regions retain their colors when the explorer stretches the viewBox', () => {
  const slots = [...topicAnchors, [112, 407], [290, 88], [589, 302], [353, 198],
    [268, 522], [599, 415], [167, 301], [409, 590]]
  const expected = [0, 1, 2, 3, 1, 1, 2, 2, 3, 3, 1, 3]
  assert.deepEqual(topicColors, ['#67f3cd', '#9b99ff', '#63bcff', '#efb776'])
  for (const [width, height] of [[700, 680], [1278, 572], [372, 624]]) {
    const regions = slots.map(([x, y], i) => i ? topicRegion(x * width / 700, y * height / 680, width, height) : 0)
    assert.deepEqual(regions, expected)
  }
})

test('homepage-sized networks use the same four main anchors and three node sizes', () => {
  const nodes = makeNodes(12)
  const edges = [[0, 1], [0, 2], [0, 3], [0, 4], [0, 5], [1, 6], [1, 7], [2, 8], [2, 9], [3, 10], [3, 11]]
    .map(([a, b]) => ({ source: nodes[a], target: nodes[b] }))
  const points = layoutGraph(nodes, edges, 1200, 600)
  const [hub, left, right, lower] = points
  assert.deepEqual(points.map(p => p.r), points.map((_, i) => topicRadius(i)))
  assert.deepEqual(points.slice(0, 4).map(p => p.region), [0, 1, 2, 3])
  assert.ok(left.x < hub.x && left.y < hub.y)
  assert.ok(right.x > hub.x && right.y < hub.y)
  assert.ok(lower.x > hub.x && lower.y > hub.y)
  assert.equal(linkBend(hub, right, [hub, right]), 0)
})

test('layout is stable across reloads and weights distinct neighbors, not repeated evidence', () => {
  const nodes = makeNodes(9)
  const edges = nodes.slice(1).map(target => ({ source: nodes[0], target }))
  const layout = layoutGraph(nodes, edges, 1080, 590)
  const reversed = { source: nodes[1], target: nodes[0] }
  assert.deepEqual(layoutGraph([...nodes].reverse(), [...edges, reversed, edges[0]], 1080, 590), layout)
  assert.equal(layout[0].neighbors.size, 8)
  assert.ok(layout[0].r > layout[1].r)
  assert.ok(Math.abs(layout[0].x - 540) < 1)
  assert.ok(Math.abs(layout[0].y - 295) < 10)
  assert.ok(nodes.every(node => !('x' in node)))
})

test('zero, one, and two entities have well-defined positions on a narrow screen', () => {
  assert.deepEqual(layoutGraph([], [], 360, 540), [])
  const [single] = layoutGraph(makeNodes(1), [], 360, 540)
  assert.equal(single.x, 180)
  const [a, b] = layoutGraph(makeNodes(2), [], 360, 540)
  assert.equal(a.x, b.x)
  assert.ok(b.y - a.y > a.r + b.r)
})

test('a full subgraph keeps the node disks separate and inside the viewport', () => {
  const nodes = makeNodes(200)
  const edges = nodes.slice(1).map((target, i) => ({ source: nodes[Math.floor(i / 2)], target }))
  for (const [width, height] of [[1220, 540], [360, 580], [320, 432]]) {
    const points = layoutGraph(nodes, edges, width, height)
    assert.equal(points.length, nodes.length)
    for (const [index, p] of points.entries()) {
      assert.ok(p.x >= p.r && p.x + p.r <= width)
      assert.ok(p.y >= p.r && p.y + p.r <= height)
      for (const q of points.slice(index + 1)) {
        assert.ok(Math.hypot(p.x - q.x, p.y - q.y) >= p.r + q.r)
      }
    }
  }
})

test('a long link bends around an unrelated intervening node and ends outside the target', () => {
  const a = { x: 20, y: 130, r: 12 }
  const b = { x: 480, y: 130, r: 14 }
  const obstacle = { x: 250, y: 130, r: 25 }
  const path = edgePath(a, b, linkBend(a, b, [a, b, obstacle]))
  const mid = pointOnEdge(path, .5)
  assert.ok(Math.abs(mid.y - obstacle.y) > obstacle.r)
  assert.ok(path.x1 > a.x + a.r && path.x2 < b.x - b.r)
})

test('names take priority over edge captions, and offscreen nodes have no floating labels', () => {
  const points = [30, 140, 250, -45].map((x, id) => ({ x, y: 64, id, r: 9, textWidth: 38 }))
  const path = { ...edgePath(points[0], points[2]), textWidth: 24 }
  const tooWide = { ...path, textWidth: 90 }
  placeLabels(points, [path, tooWide], 300, 150, undefined, true)
  assert.ok(points[1].label)
  assert.equal(points[3].label, undefined)
  assert.ok(Math.abs(path.label.x - points[1].x) > points[1].r + path.textWidth / 2)
  assert.equal(tooWide.label, undefined)
  const link = { ...edgePath(points[0], points[2]), textWidth: 24 }
  placeLabels([], [link], 300, 150, undefined, false)
  assert.equal(link.label, undefined)
  placeLabels([], [link], 300, 150, undefined, true)
  assert.ok(link.label)
})

test('Chinese and English graph data use consistent labels and theme-specific colors', () => {
  assert.equal(entityLabel('TECHNOLOGY'), '技术')
  assert.equal(entityColor('概念', true), entityColor('concept', true))
  assert.notEqual(entityColor('人物', true), entityColor('人物', false))
  assert.notEqual(entityColor('人物', true), entityColor('产品', true))
  assert.equal(entityLabel('知识领域'), '知识领域')
  assert.equal(relationLabel('relatedto'), '相关')
  assert.equal(relationLabel('参与'), '参与')
})

test('dense views reveal additional captions on zoom and always prioritize the active entity', () => {
  const makePoints = () => makeNodes(45).map(({ id }) => ({
    id, x: 60 + (id % 9) * 110, y: 32 + Math.floor(id / 9) * 84, r: 5, textWidth: 54,
    neighbors: new Set(id < 30 ? [(id + 1) % 30] : []),
  }))
  const initial = makePoints()
  placeLabels(initial, [], 1000, 420, null, false)
  assert.equal(initial.filter(p => p.label).length, 14)
  assert.equal(initial.at(-1).label, undefined)
  const hover = makePoints()
  placeLabels(hover, [], 1000, 420, 44, false)
  assert.ok(hover.at(-1).label)
  const zoomed = makePoints()
  placeLabels(zoomed, [], 1000, 420, null, false, 3)
  assert.ok(zoomed.filter(p => p.label).length > 30)
})
