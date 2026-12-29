<script setup>
import { computed, ref, watch } from 'vue'
import { api } from '../api'
import { topicColors } from '../graphTypes.js'
import { topicAnchors, topicRadius, topicRegion } from '../graphLayout.js'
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
    const [x, y] = slots[i]
    const color = topicColors[i ? topicRegion(x, y) : 0]
    const limit = i === 0 ? 4 : 7
    const chars = Array.from(name)
    const label = chars.length > limit ? chars.slice(0, limit - 1).join('') + '…' : name
    return { id, name, label, x, y, color, r: topicRadius(i), hot: active.value === id }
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
          :y="i ? point.r + 28 : 6">{{ point.label }}</text>
      </g>
    </GraphScene>
    <figcaption>
      <span v-if="!data">{{ status }} · 示例图谱 · </span>点击节点，围绕主题提问
    </figcaption>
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
