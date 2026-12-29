<script setup>
import { computed, ref, watch } from 'vue'
import { api } from '../api'

const props = defineProps({ kbId: Number })
const emit = defineEmits(['select'])
const hovered = ref(null)
const focused = ref(null)
const active = computed(() => hovered.value ?? focused.value)
const pulse = ref(null)

function select(point) {
  pulse.value = { id: point.id, key: (pulse.value?.key ?? 0) + 1 }
  emit('select', point.name)
}

// Fixed slots keep labels legible and avoid running a force simulation on the landing page.
const slots = [
  [340, 330, 0], [174, 190, 1], [504, 174, 2], [484, 488, 3],
  [112, 407, 1], [290, 88, 1], [589, 302, 2], [353, 198, 2],
  [268, 522, 3], [599, 415, 3], [167, 301, 1], [409, 590, 3],
]
const colors = ['#67f3cd', '#9b99ff', '#63bcff', '#efb776']
const example = {
  nodes: ['知识检索', '产品设计', '研发文档', '用户研究', '交互原型', '设计规范',
    '向量索引', '混合搜索', '用户访谈', '使用反馈', '搜索体验', '满意度']
    .map((name, id) => ({ id, name })),
  edges: [[0,1],[0,2],[0,3],[0,4],[0,6],[0,7],[0,8],[0,10],[1,4],[1,5],[1,7],[1,10],
    [2,5],[2,6],[2,7],[3,6],[3,8],[3,9],[3,11],[4,8],[4,10],[6,9],[7,10],[8,11]]
    .map(([source_id, target_id]) => ({ source_id, target_id })),
}

const data = ref(null)
const status = ref('')
watch(() => props.kbId, async (kbId, _, cleanup) => {
  const controller = new AbortController()
  cleanup(() => controller.abort())
  hovered.value = focused.value = pulse.value = null
  data.value = null
  status.value = '正在加载图谱'
  try {
    const graph = await api.getSubgraph({ kb_id: kbId, limit: slots.length }, controller.signal)
    if (controller.signal.aborted) return
    if (graph.nodes.length) data.value = graph
    status.value = data.value ? '' : '暂无数据'
  } catch {
    if (!controller.signal.aborted) status.value = '图谱暂不可用'
  }
}, { immediate: true })

const preview = computed(() => {
  const { nodes, edges } = data.value ?? example
  const degree = new Map()
  for (const { source_id, target_id } of edges) {
    for (const id of [source_id, target_id]) degree.set(id, (degree.get(id) ?? 0) + 1)
  }
  const ranked = !data.value ? nodes : [...nodes].sort((a, b) => (degree.get(b.id) ?? 0) - (degree.get(a.id) ?? 0))
  const points = ranked.slice(0, slots.length).map(({ id, name }, i) => {
    const [x, y, color] = slots[i]
    const limit = i === 0 ? 4 : 7
    const chars = Array.from(name)
    const label = chars.length > limit ? chars.slice(0, limit - 1).join('') + '…' : name
    return { id, name, label, x, y, color, r: i === 0 ? 44 : i < 4 ? 25 : 8 }
  })
  const byId = new Map(points.map(point => [point.id, point]))
  const lines = edges.map(edge => [byId.get(edge.source_id), byId.get(edge.target_id)])
    .filter(([a, b]) => a && b)
  return { points, lines }
})

// Decorative particles are independent of the graph's entity relationships.
const stars = Array.from({ length: 360 }, () => ({
  x: Math.random() * 700, y: Math.random() * 700, r: Math.random() * 1.4,
}))
const dust = slots.flatMap(([x, y, color]) => Array.from({ length: 9 }, () => {
  const angle = Math.random() * 2 * Math.PI
  const distance = 46 + Math.random() * 68
  const cx = x + Math.cos(angle) * distance
  const cy = y + Math.sin(angle) * distance
  return { x, y, cx, cy, color, r: 1 + Math.random() * 3 }
}))
</script>

<template>
  <figure class="home-graph">
    <svg viewBox="0 0 700 680" aria-label="知识图谱预览">
      <defs>
        <radialGradient v-for="(color, i) in colors" :id="'halo-' + i" :key="color">
          <stop :stop-color="color" stop-opacity=".32" />
          <stop offset="1" :stop-color="color" stop-opacity="0" />
        </radialGradient>
      </defs>
      <g v-once aria-hidden="true" opacity=".38" fill="#95e9dd">
        <circle v-for="(s, i) in stars" :key="i" :cx="s.x" :cy="s.y" :r="s.r" />
      </g>
      <g v-once aria-hidden="true">
        <g v-for="(d, i) in dust" :key="i">
          <line :x1="d.x" :y1="d.y" :x2="d.cx" :y2="d.cy" stroke="#8ad3db" opacity=".13"/>
          <circle :cx="d.cx" :cy="d.cy" :r="d.r" :fill="colors[d.color]" opacity=".65"/>
        </g>
      </g>
      <g aria-hidden="true" pointer-events="none">
        <circle v-for="(point, i) in preview.points" :key="'halo-' + point.id"
          class="halo" :cx="point.x" :cy="point.y" :style="{ '--index': i }"
          :r="point.r * 2 + 32" :fill="`url(#halo-${point.color})`" />
        <line v-for="([a, b], i) in preview.lines" :key="i"
          class="connection" :class="{ lit: active === a.id || active === b.id }"
          :x1="a.x" :y1="a.y" :x2="b.x" :y2="b.y" />
        <line v-for="([a, b], i) in preview.lines.slice(0, 6)" :key="'signal-' + i"
          class="signal" pathLength="100" :stroke="colors[b.color]"
          :style="{ animationDelay: (-i * 1.37) + 's' }"
          :x1="a.x" :y1="a.y" :x2="b.x" :y2="b.y" />
      </g>
      <g v-for="(point, i) in preview.points" :key="point.id"
        class="topic" :class="{ center: i === 0, highlighted: active === point.id }"
        role="button" tabindex="0" :aria-label="'围绕' + point.name + '提问'"
        :transform="`translate(${point.x} ${point.y})`" :color="colors[point.color]"
        @mouseenter="hovered = point.id" @mouseleave="hovered = null"
        @focus="focused = point.id" @blur="focused = null"
        @click="select(point)"
        @keydown.enter.prevent="select(point)"
        @keydown.space.prevent="select(point)">
        <title>{{ point.name }}</title>
        <circle :r="Math.max(28, point.r)" fill="transparent"/>
        <circle :r="point.r + 7" fill="none" stroke="currentColor" opacity=".45"/>
        <circle v-if="pulse?.id === point.id" :key="pulse.key" class="ripple"
          :r="point.r + 8" fill="none" stroke="currentColor" pointer-events="none"/>
        <circle class="core" :r="point.r" fill="currentColor"/>
        <text text-anchor="middle" :fill="i ? 'var(--color-text)' : '#10312b'"
          :font-size="i ? 18 : 16" :font-weight="i < 4 ? 600 : 450"
          :y="i ? point.r + 28 : 6">{{ point.label }}</text>
      </g>
    </svg>
    <figcaption>
      <span v-if="!data">{{ status }} · 示例图谱 · </span>点击节点，围绕主题提问
    </figcaption>
  </figure>
</template>

<style scoped>
.home-graph {
  background: radial-gradient(ellipse, #1c998c22, transparent 68%);
  color: var(--color-text-secondary);
  text-align: center;
  font-size: 12px;
}
.home-graph svg { width: 100%; max-height: calc(100svh - 136px); min-height: 320px; }
.topic { cursor: pointer; }
.topic.highlighted .core { filter: drop-shadow(0 0 8px currentColor); }
.connection { stroke: currentColor; opacity: .31; }
.connection.lit { stroke: var(--color-primary); stroke-width: 2; opacity: .9; }
.signal, .ripple { opacity: 0; }

@media (prefers-reduced-motion: no-preference) {
  .home-graph { animation: graph-in .6s ease-out both; }
  .connection { transition: stroke .2s, stroke-width .2s, opacity .2s; }
  .signal {
    stroke-linecap: round;
    stroke-width: 2.5;
    stroke-dasharray: 4 106;
    animation: travel 5.8s linear infinite;
  }
  .core, .halo, .ripple {
    transform-box: fill-box;
    transform-origin: center;
  }
  .core { transition: transform .22s ease-out; }
  .highlighted .core { transform: scale(1.12); }
  .halo { animation: breathe 5s ease-in-out calc(var(--index) * -.71s) infinite; }
  .ripple { animation: radiate .68s ease-out; }
}
@keyframes graph-in {
  from { opacity: 0; transform: scale(.975); }
}
@keyframes breathe {
  0%, 100% { transform: scale(.85); opacity: .55; }
  50% { transform: scale(1.12); opacity: 1; }
}
@keyframes travel {
  0% { stroke-dashoffset: 4; }
  10%, 39% { opacity: .9; }
  50%, 100% { stroke-dashoffset: -100; opacity: 0; }
}
@keyframes radiate {
  from { opacity: .95; stroke-width: 2; }
  to { transform: scale(2.1); opacity: 0; }
}
.topic text { paint-order: stroke; }
.topic:not(.center) text { stroke: var(--color-bg); stroke-width: 4px; }
</style>
