<script setup>
import { computed, ref, shallowRef, watch, onMounted, onBeforeUnmount } from 'vue'
import GraphScene from './GraphScene.vue'
import { theme } from '../theme.js'
import { entityColor, entityLabel, relationLabel, topicColors } from '../graphTypes.js'
import { layoutGraph, linkBend, edgePath, placeLabels } from '../graphLayout.js'
import { graphText } from '../graphView.js'

const props = defineProps({
  nodes: { type: Array, required: true },
  edges: { type: Array, required: true },
  selectedNode: Object,
  selectedEdge: Object,
  centerId: { type: [Number, String], default: null },
  ranked: Boolean,
  showRelations: Boolean,
  colorByType: Boolean,
})
const emit = defineEmits(['node', 'edge', 'clear'])
const pulse = ref(null)
const viewport = ref(null)
const size = shallowRef({ width: 0, height: 0 })
const layout = shallowRef([])
const hoveredId = ref(null)
const focusedId = ref(null)
const hoveredEdge = ref(null)
const scale = ref(1)
const offset = shallowRef({ x: 0, y: 0 })
const ctx = document.createElement('canvas').getContext('2d')
let observer
let adjusted = false
const minScale = .25, maxScale = 5
const font = 'system-ui, "PingFang SC", sans-serif'
const measures = new Map()
function measure(text, px, weight) {
  const key = [px, weight, text].join(':')
  if (!measures.has(key)) {
    ctx.font = weight + ' ' + px + 'px ' + font
    measures.set(key, Math.ceil(ctx.measureText(text).width))
  }
  return measures.get(key)
}

function fit() {
  adjusted = false
  scale.value = 1
  offset.value = { x: 0, y: 0 }
  const { width, height } = size.value
  layout.value = layoutGraph(props.nodes, props.edges, width, height, props.centerId, props.ranked)
}

function viewportSize() {
  const { clientWidth: width, clientHeight: height } = viewport.value
  return width && height ? { width, height } : size.value
}
function resize() {
  const { width, height } = viewportSize()
  if (width === size.value.width && height === size.value.height) return
  const previous = size.value
  size.value = { width, height }
  if (previous.width && previous.height && (adjusted || scale.value !== 1 || offset.value.x || offset.value.y)) {
    // Opening the inspector must not drop a user's zoom or return a panned graph to the origin.
    const next = {
      x: offset.value.x + (width - previous.width) / 2,
      y: offset.value.y + (height - previous.height) / 2,
    }
    const point = layout.value.find(p => p.id === props.selectedNode?.id)
    if (point) {
      const margin = Math.min(78, point.r * Math.sqrt(scale.value) + 20, width / 2, height / 2)
      const x = point.x * scale.value + next.x, y = point.y * scale.value + next.y
      next.x += Math.max(margin, Math.min(x, width - margin)) - x
      next.y += Math.max(margin, Math.min(y, height - margin)) - y
    }
    offset.value = next
  } else fit()
}
// Keep the point under the pointer still while zooming or pinching.
function zoom(factor, anchor = { x: size.value.width / 2, y: size.value.height / 2 }, target = anchor) {
  const next = Math.min(maxScale, Math.max(minScale, scale.value * factor))
  const ratio = next / scale.value
  offset.value = {
    x: target.x - (anchor.x - offset.value.x) * ratio,
    y: target.y - (anchor.y - offset.value.y) * ratio,
  }
  scale.value = next
}
const nodeColors = computed(() => new Map(layout.value.map(p => [
  p.id, props.colorByType ? entityColor(p.node.type, theme.value === 'dark') : topicColors[p.region],
])))
const neighborLimit = computed(() => {
  const { width, height } = size.value
  if (width < 345 || height < 260) return 4
  if (width < 540 || height < 340) return 6
  if (width < 720 || height < 415) return 8
  return 12
})
defineExpose({ fit, zoom, scale, minScale, maxScale, nodeColors, neighborLimit })

const activeId = computed(() => props.centerId ??
  hoveredId.value ?? focusedId.value ?? props.selectedNode?.id)
const activeEdge = computed(() => hoveredEdge.value ?? props.selectedEdge)
const scene = computed(() => {
  const { width, height } = size.value
  const zoom = scale.value
  const edge = activeEdge.value
  const active = activeId.value
  const focus = layout.value.find(p => p.id === active)
  const hover = hoveredId.value ?? focusedId.value
  const spoke = props.centerId != null && hover !== active ? hover : null
  const small = width < 560 || height < 380
  const captionWidth = !small ? 202 : props.centerId != null ? Math.min(width * .45, 145) : 110
  const crowded = layout.value.length > 36
  const points = layout.value.map(p => {
    const hot = active === p.id || props.selectedNode?.id === p.id || hoveredId.value === p.id || focusedId.value === p.id
    const lit = hot || (spoke == null && !edge && focus?.neighbors.has(p.id)) ||
      edge?.source.id === p.id || edge?.target.id === p.id
    const r = Math.min(62, Math.max(3, p.r * Math.sqrt(zoom)))
    const inside = p.primary && r >= 23
    let px = crowded ? 12 : small ? 13 : 18
    if (inside) {
      px = small ? 12 : 16
      if (measure(p.node.name, px, 600) > r * 1.8) px = small ? 12 : 14
    }
    const weight = inside || p.r >= 18 ? 600 : 450
    const textWidth = measure(p.node.name, px, weight)
    const title = inside ? graphText(p.node.name, r * 1.7 / px) : []
    return {
      ...p, r, hot, inside, title, px, weight, color: nodeColors.value.get(p.id), related: !p.node.isMatched,
      x: p.x * zoom + offset.value.x, y: p.y * zoom + offset.value.y,
      textWidth: Math.min(textWidth + 3, captionWidth),
      dim: (focus || edge) && !lit,
    }
  })
  const byId = new Map(points.map(p => [p.id, p]))
  const paths = []
  for (const link of props.edges) {
    const from = byId.get(link.source.id), to = byId.get(link.target.id)
    if (!from || !to) continue
    const lit = edge ? link.id === edge.id : from.id === (spoke ?? active) || to.id === (spoke ?? active)
    const label = relationLabel(link.type)
    const bend = link.curve ? link.curve * Math.sqrt(zoom) : linkBend(from, to, points)
    const curve = edgePath(from, to, bend)
    const { x1, x2, y1, y2, cx, cy } = curve
    const arrow = props.showRelations || lit
    const d = !bend && !arrow && from !== to
      ? `M${from.x} ${from.y}L${to.x} ${to.y}`
      : `M${x1} ${y1}Q${cx} ${cy} ${x2} ${y2}`
    paths.push({
      ...curve, id: link.id, edge: link, lit, d, arrow, color: to.color,
      dim: (focus || edge) && !lit, labelText: label, textWidth: Math.min(96, measure(label, 11, 500)),
    })
  }
  if (props.selectedEdge) paths.sort((a, b) =>
    Number(b.edge.id === props.selectedEdge.id) - Number(a.edge.id === props.selectedEdge.id))
  placeLabels(points, paths, width, height, active, props.showRelations, zoom)
  return { points, paths }
})

function select(node) {
  pulse.value = { id: node.id, key: (pulse.value?.key ?? 0) + 1 }
  emit('node', node)
}

// Save the overview before the inspector changes the viewport. A trip into
// one node's neighborhood and back should preserve drag positions and zoom.
let previousView = null
const hasInspector = computed(() => !!(props.selectedNode || props.selectedEdge))
watch([() => props.nodes, () => props.edges, () => props.centerId, hasInspector], (next, previous) => {
  const [nodes, edges, center] = next
  const [oldNodes, oldEdges, oldCenter] = previous
  if (nodes === oldNodes && edges === oldEdges && center === oldCenter) {
    resize()
    return
  }
  measures.clear()
  hoveredId.value = hoveredEdge.value = focusedId.value = null
  if (oldCenter == null && center != null) {
    previousView = { nodes: oldNodes, edges: oldEdges, layout: layout.value, scale: scale.value, offset: offset.value,
      adjusted, ...size.value }
  }
  const saved = previousView
  if (center == null) previousView = null
  size.value = viewportSize()
  if (center == null && saved && saved.nodes === nodes && saved.edges === edges &&
      saved.width === size.value.width && saved.height === size.value.height) {
    layout.value = saved.layout
    scale.value = saved.scale
    offset.value = saved.offset
    adjusted = saved.adjusted
    return
  }
  fit()
}, { flush: 'post' })

onMounted(() => {
  resize()
  observer = new ResizeObserver(resize)
  observer.observe(viewport.value)
  window.addEventListener('resize', resize)
})
onBeforeUnmount(() => {
  observer?.disconnect()
  window.removeEventListener('resize', resize)
})

// Mouse, pen and touch share the same drag logic. A short tap still follows the
// native button's click path, whereas a drag must never expand a node.
const pointers = new Map()
const moving = ref(false)
let origin, dragTarget
function pointerPosition(event) {
  const bounds = viewport.value.getBoundingClientRect()
  return { x: event.clientX - bounds.left, y: event.clientY - bounds.top }
}
function gesture() {
  const [a, b] = pointers.values()
  if (!b) return a
  return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, distance: Math.hypot(a.x - b.x, a.y - b.y) }
}
function pointerDown(event) {
  if (event.button > 1) return
  ignoreClick = false
  if (event.button === 1) event.preventDefault()
  const pos = pointerPosition(event)
  pointers.set(event.pointerId, pos)
  const button = event.target.closest('button')
  const target = button || viewport.value
  target.setPointerCapture(event.pointerId)
  if (pointers.size > 1) {
    moving.value = true
    dragTarget = null
    return
  }
  origin = pos
  moving.value = false
  dragTarget = !event.shiftKey && event.button === 0 ? button?.dataset.node : null
}
function pointerMove(event) {
  if (!pointers.has(event.pointerId)) return
  const prev = gesture()
  const pos = pointerPosition(event)
  if (!moving.value && Math.hypot(pos.x - origin.x, pos.y - origin.y) < 4) return
  moving.value = true
  pointers.set(event.pointerId, pos)
  const next = gesture()
  if (dragTarget != null) {
    adjusted = true
    const dx = (next.x - prev.x) / scale.value
    const dy = (next.y - prev.y) / scale.value
    layout.value = layout.value.map(p => String(p.id) === dragTarget ? { ...p, x: p.x + dx, y: p.y + dy } : p)
  } else {
    zoom(prev.distance && next.distance ? next.distance / prev.distance : 1, prev, next)
  }
}
let ignoreClick = false
function pointerUp(event) {
  if (!pointers.delete(event.pointerId)) return
  if (pointers.size === 0) {
    ignoreClick = moving.value
    moving.value = false
    if (event.pointerType !== 'mouse') hoveredId.value = hoveredEdge.value = null
  }
}
function guardClick(event) {
  if (ignoreClick && event.detail) event.stopPropagation()
  ignoreClick = false
}
function navigate(event) {
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key]
  if (!step) return
  event.preventDefault()
  const buttons = [...viewport.value.querySelectorAll('[data-node]')]
  const next = buttons[(buttons.indexOf(event.target) + step + buttons.length) % buttons.length]
  const point = scene.value.points.find(p => String(p.id) === next?.dataset.node)
  if (!point) return
  const { width, height } = size.value
  if (point.x < 32 || point.x > width - 32 || point.y < 32 || point.y > height - 32) {
    offset.value = { x: offset.value.x + width / 2 - point.x, y: offset.value.y + height / 2 - point.y }
  }
  next.focus({ preventScroll: true })
}
</script>

<template>
  <div ref="viewport" class="graph-canvas graph-field" :class="{ moving }" role="group"
    aria-label="关系图谱，方向键切换实体，回车查看关联"
    @pointerdown="pointerDown" @pointermove="pointerMove" @pointerup="pointerUp"
    @pointercancel="pointerUp" @lostpointercapture="pointerUp"
    @click.capture="guardClick" @click.self="emit('clear')"
    @wheel.prevent="zoom($event.deltaY < 0 ? 1.12 : 1 / 1.12, pointerPosition($event))">
    <GraphScene v-if="size.width && size.height" :width="size.width" :height="size.height"
      :points="scene.points" :paths="scene.paths" :pulse="pulse" aria-hidden="true" />
    <template v-for="path in scene.paths" :key="path.edge.id">
      <button v-if="path.label" type="button" class="relation-label" tabindex="-1"
        :class="{ lit: path.lit, dim: path.dim }"
        :title="path.edge.source.name + ' → ' + path.labelText + ' → ' + path.edge.target.name"
        :aria-label="'查看关系来源 ' + path.edge.source.name + ' ' + path.labelText + ' ' + path.edge.target.name"
        :style="{ left: path.label.x + 'px', top: path.label.y + 'px' }"
        @pointermove="!moving && $event.pointerType !== 'touch' && (hoveredEdge = path.edge)" @pointerleave="hoveredEdge = null"
        @click="emit('edge', path.edge)">
        {{ path.labelText }}
      </button>
    </template>
    <button v-for="(point, index) in scene.points" :key="'node-' + point.id"
      type="button" class="graph-node" :data-node="point.id"
      :class="{ hot: point.hot, dim: point.dim, small: point.r < 7 }"
      :tabindex="index === 0 ? 0 : -1"
      :title="point.node.name + ' · ' + entityLabel(point.node.type)"
      :aria-label="point.node.name + '，' + entityLabel(point.node.type) + '，当前视图中有 ' + point.neighbors.size + ' 个关联实体'"
      :aria-pressed="selectedNode?.id === point.id"
      :style="{ left: point.x + 'px', top: point.y + 'px', '--diameter': point.r * 2 + 'px',
        fontSize: point.px + 'px', fontWeight: point.weight }"
      @pointermove="!moving && $event.pointerType !== 'touch' && (hoveredId = point.id)" @pointerleave="hoveredId = null"
      @focus="focusedId = $event.target.matches(':focus-visible') ? point.id : null"
      @blur="focusedId = null" @keydown="navigate" @click="select(point.node)">
      <span v-if="point.inside" class="node-title" :class="{ typed: colorByType }">
        <span v-for="(line, i) in point.title" :key="i">{{ line }}</span>
      </span>
      <span v-if="point.label" class="node-caption"
        :style="{ left: 'calc(50% + ' + (point.label.x - point.x) + 'px)',
          top: 'calc(50% + ' + (point.label.y - point.y) + 'px)', maxWidth: point.textWidth + 'px' }">
        {{ point.node.name }}
      </span>
    </button>
  </div>
</template>

<style scoped>
.graph-canvas {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow: clip;
  touch-action: none;
  user-select: none;
  cursor: grab;
}
.graph-scene {
  display: block;
  pointer-events: none;
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
}
.graph-canvas.moving, .moving button { cursor: grabbing; }
.graph-node, .relation-label {
  position: absolute;
  translate: -50% -50%;
  display: grid;
  place-items: center;
  transition: opacity .18s, background .18s, color .18s;
}
.graph-node {
  width: max(24px, var(--diameter));
  height: max(24px, var(--diameter));
  border-radius: 50%;
  white-space: nowrap;
  line-height: 1.3;
  color: var(--color-text);
  cursor: grab;
}
.graph-node:focus-visible { outline-offset: 7px; }
.node-title {
  max-width: calc(var(--diameter) * .9);
  color: #10312b;
}
.node-title span {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
}
[data-theme="light"] .node-title.typed { color: white; }
.small { width: max(16px, var(--diameter)); height: max(16px, var(--diameter)); }
.hot { z-index: 2; }
.node-caption {
  position: absolute;
  translate: -50% -50%;
  overflow: hidden;
  text-overflow: ellipsis;
  paint-order: stroke fill;
  -webkit-text-stroke: 4px var(--color-bg);
  padding: 2px;
  box-sizing: content-box;
}
.relation-label {
  max-width: 114px;
  display: block;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  padding: 2px 8px;
  font-size: 11px;
  font-weight: 500;
  line-height: 16px;
  border: 1px solid var(--color-border-light);
  border-radius: 100px;
  background: var(--graph-caption);
  color: var(--color-text-secondary);
}
.relation-label.lit, .relation-label:hover {
  border-color: var(--color-primary);
  color: var(--color-primary);
  background: var(--color-primary-bg);
  z-index: 1;
}
.dim { opacity: .28; }
</style>
