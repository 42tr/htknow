<script setup>
import { computed, ref, watch } from 'vue'
import { api } from '../api'
import { topicColors } from '../graphTypes.js'
import { topicAnchors, topicRadius, topicRegion } from '../graphLayout.js'
import { coreGraph, graphText } from '../graphView.js'
import GraphScene from './GraphScene.vue'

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
  ...topicAnchors,
  [112, 407], [290, 88], [589, 302], [353, 198],
  [268, 522], [599, 415], [167, 301], [409, 590],
]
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
    const graph = await api.getSubgraph({ kb_id: kbId, limit: 200 }, controller.signal)
    if (controller.signal.aborted) return
    if (graph.nodes.length) data.value = graph
    status.value = data.value ? '' : '暂无数据'
  } catch {
    if (!controller.signal.aborted) status.value = '图谱暂不可用'
  }
}, { immediate: true })

const topics = computed(() => {
  if (!data.value) return example
  const { nodes, edges } = coreGraph(data.value.nodes, data.value.edges, slots.length)
  // Keep the four topic anchors fixed. Place the remaining nodes close to
  // their own branch, even if the server returned them in a different order.
  const available = slots.map((_, i) => i).slice(topicAnchors.length, nodes.length)
  const positions = new Map()
  const placed = []
  for (const [i, node] of nodes.entries()) {
    let index = i
    if (i >= topicAnchors.length) {
      const nearby = edges.flatMap(({ source_id: a, target_id: b }) =>
        a === node.id ? [positions.get(b)] : b === node.id ? [positions.get(a)] : []).filter(Boolean)
      const distance = j => nearby.reduce((sum, [x, y]) => sum + Math.hypot(x - slots[j][0], y - slots[j][1]), 0)
      index = available.sort((a, b) => distance(a) - distance(b)).shift()
    }
    positions.set(node.id, slots[index])
    placed[index] = node
  }
  return { nodes: placed, edges }
})

const preview = computed(() => {
  const { nodes, edges } = topics.value
  const points = nodes.map(({ id, name }, i) => {
    const [x, y] = slots[i]
    const color = topicColors[i ? topicRegion(x, y) : 0]
    const lines = graphText(name, i ? 7.5 : 4.75)
    return { id, name, lines, x, y, color, r: topicRadius(i), hot: active.value === id }
  })
  const byId = new Map(points.map(point => [point.id, point]))
  const paths = edges.map(edge => [byId.get(edge.source_id), byId.get(edge.target_id)])
    .filter(([a, b]) => a && b)
    .map(([a, b], i) => ({
      id: i, d: `M${a.x} ${a.y}L${b.x} ${b.y}`, lit: a.hot || b.hot, color: b.color,
    }))
  return { points, paths }
})
</script>

<template>
  <figure class="home-graph graph-field">
    <GraphScene :width="700" :height="680" :points="preview.points" :paths="preview.paths"
      :pulse="pulse" aria-label="知识图谱预览">
      <g v-for="(point, i) in preview.points" :key="point.id"
        class="topic" :class="{ center: i === 0 }"
        role="button" tabindex="0" :aria-label="'围绕' + point.name + '提问'"
        :transform="`translate(${point.x} ${point.y})`"
        @mouseenter="hovered = point.id" @mouseleave="hovered = null"
        @focus="focused = point.id" @blur="focused = null"
        @click="select(point)"
        @keydown.enter.prevent="select(point)"
        @keydown.space.prevent="select(point)">
        <title>{{ point.name }}</title>
        <circle :r="Math.max(28, point.r)" fill="transparent"/>
        <text text-anchor="middle" :fill="i ? 'var(--color-text)' : '#10312b'"
          :font-size="i ? 18 : 16" :font-weight="i < 4 ? 600 : 450"
          :y="i ? point.r + 28 : 6 - (point.lines.length - 1) * 9">
          <tspan v-for="(line, j) in point.lines" :key="j" x="0" :dy="j ? (i ? 21 : 18) : 0">{{ line }}</tspan>
        </text>
      </g>
    </GraphScene>
    <figcaption v-if="!data" :title="status">示例图谱<span class="sr-only">，{{ status }}</span></figcaption>
  </figure>
</template>

<style scoped>
.home-graph {
  color: var(--color-text-secondary);
  text-align: center;
  font-size: 12px;
}
.home-graph svg { width: 100%; max-height: calc(100svh - 136px); min-height: 320px; }
.topic { cursor: pointer; }
.topic text { paint-order: stroke; }
.topic:not(.center) text { stroke: var(--color-bg); stroke-width: 4px; }
</style>
