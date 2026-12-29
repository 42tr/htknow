<script setup>
import { ref, computed, watch, nextTick, onMounted, onBeforeUnmount } from 'vue'
import { api } from '../api.js'
import { theme } from '../theme.js'
import { entityColor, entityLabel, relationLabel } from '../graphTypes.js'
import { coreGraph, neighborsOf, neighborPage } from '../graphView.js'
import { FilterX, Focus, RefreshCw, Tag } from '@lucide/vue'
import IconButton from './IconButton.vue'
import GraphIcon from './GraphIcon.vue'
import GraphCanvas from './GraphCanvas.vue'
import EntityDetail from './EntityDetail.vue'

const props = defineProps({
  kbId: { type: [Number, String], default: null },
  fileId: { type: [Number, String], default: null },
  query: { type: String, default: null },
  entityType: { type: String, default: null },
  maxNodes: { type: Number, default: 50 },
})
const emit = defineEmits(['refresh'])

const canvas = ref(null)
const explorer = ref(null)
const inspector = ref(null)
const panel = ref('')
const loading = ref(false)
const loadError = ref('')
const truncated = ref(false)
const selectedNode = ref(null)
const selectedEdge = ref(null)
const edgeEvidence = ref([])
const evidenceLoading = ref(false)
const evidenceError = ref('')
const detailId = ref(null)
const searchQuery = ref('')
const selectedEntityTypes = ref([])
const selectedRelationTypes = ref([])
const showRelations = ref(false)
const showFocusedRelations = ref(true)
const showAll = ref(false)
const page = ref(0)
const colorByType = ref(false)
const allNodes = ref([])
const allEdges = ref([])
const largeGraph = computed(() => allNodes.value.length > 32)
const activeFilterCount = computed(() => selectedEntityTypes.value.length + selectedRelationTypes.value.length)
const filtered = computed(() => activeFilterCount.value > 0 || !!searchQuery.value.trim())

const typedNodes = computed(() => !selectedEntityTypes.value.length ? allNodes.value :
  allNodes.value.filter(node => selectedEntityTypes.value.includes(node.type)))
const nodes = computed(() => {
  const term = searchQuery.value.trim().toLowerCase()
  return term ? typedNodes.value.filter(node => node.name.toLowerCase().includes(term)) : typedNodes.value
})
function edgesFor(subset) {
  const ids = new Set(subset.map(n => n.id))
  return allEdges.value.filter(e => ids.has(e.source.id) && ids.has(e.target.id) &&
    (!selectedRelationTypes.value.length || selectedRelationTypes.value.includes(e.type)))
}
const edges = computed(() => edgesFor(nodes.value))
const overview = computed(() => {
  if (filtered.value || !largeGraph.value || !edges.value.length) return null
  return coreGraph(nodes.value, edges.value)
})
const focused = computed(() => {
  if (!selectedNode.value || !largeGraph.value) return null
  // A search locates the center. Its neighbors need not match the same
  // name, but they must respect the user's type and relation filters.
  const view = neighborsOf(selectedNode.value, searchQuery.value.trim() ? edgesFor(typedNodes.value) : edges.value)
  return view.edges.length ? view : null
})
const pageSize = computed(() => canvas.value?.neighborLimit ?? 12)
const pages = computed(() => focused.value ? Math.ceil((focused.value.nodes.length - 1) / pageSize.value) : 0)
watch([focused, pageSize], () => {
  const neighbor = selectedEdge.value && focused.value?.nodes.findIndex(n => n.id !== selectedNode.value.id &&
    (n.id === selectedEdge.value.source.id || n.id === selectedEdge.value.target.id))
  page.value = neighbor > 0 ? Math.floor((neighbor - 1) / pageSize.value) : 0
})
const visible = computed(() => {
  if (focused.value) return neighborPage(focused.value, page.value, pageSize.value)
  if (!showAll.value && overview.value) return overview.value
  if (selectedRelationTypes.value.length) {
    const linked = new Set(edges.value.flatMap(e => [e.source.id, e.target.id]))
    return { nodes: nodes.value.filter(node => linked.has(node.id)), edges: edges.value }
  }
  return { nodes: nodes.value, edges: edges.value }
})
const labelsVisible = computed(() => focused.value ? showFocusedRelations.value : showRelations.value)
function toggleLabels() {
  const setting = focused.value ? showFocusedRelations : showRelations
  setting.value = !setting.value
}
const connections = computed(() => {
  const id = selectedNode.value?.id
  return visible.value.edges.filter(e => e.source.id === id || e.target.id === id)
    .map(edge => ({
      edge, outgoing: edge.source.id === id, other: edge.source.id === id ? edge.target : edge.source,
    }))
})

function countTypes(items, label) {
  const counts = new Map()
  for (const { type } of items) counts.set(type, (counts.get(type) || 0) + 1)
  return Array.from(counts, ([type, count]) => ({ type, count, label: label(type) }))
    .sort((a, b) => b.count - a.count || a.label.localeCompare(b.label, 'zh-CN'))
}
const availableEntityTypes = computed(() => countTypes(allNodes.value, entityLabel))
const availableRelationTypes = computed(() => countTypes(allEdges.value, relationLabel))
const color = type => entityColor(type, theme.value === 'dark')
const nodeColor = node => canvas.value?.nodeColors.get(node.id) ?? color(node.type)
const toggle = (types, type) => {
  const index = types.indexOf(type)
  if (index < 0) types.push(type)
  else types.splice(index, 1)
}
function clearFilters() {
  searchQuery.value = ''
  selectedEntityTypes.value = []
  selectedRelationTypes.value = []
}
function resetFilters() {
  clearFilters()
  // The clear button disappears. Keep Escape and Tab inside the open panel.
  explorer.value.querySelector(panel.value ? '.graph-popover .graph-action' : '.graph-search input')?.focus()
}
function clearSelection() {
  if (inspector.value && (inspector.value.contains(document.activeElement) ||
      document.activeElement?.closest('.graph-canvas'))) {
    const id = selectedNode.value?.id ?? selectedEdge.value?.source.id
    // A neighbor reached from a search result may not be in the previous
    // view. Wait for that view before restoring keyboard focus.
    nextTick(() => {
      const root = explorer.value
      const target = root?.querySelector('[data-node="' + id + '"]') || root?.querySelector('[data-node]') || root
      target?.focus({ preventScroll: true })
    })
  }
  selectedNode.value = null
  selectedEdge.value = null
}
function changeView(all) {
  clearSelection()
  showAll.value = all
}
function togglePanel(name) {
  panel.value = panel.value === name ? '' : name
}
function closePanel() {
  explorer.value.querySelector('[data-graph-panel="' + panel.value + '"]')?.focus()
  panel.value = ''
}
function dismiss(event) {
  if (panel.value) closePanel()
  else if (selectedNode.value || selectedEdge.value) clearSelection()
  else return
  event.stopPropagation()
}
function outsidePanel(event) {
  if (!event.target.closest('.graph-popover, [data-graph-panel]')) panel.value = ''
}
watch([searchQuery, selectedEntityTypes, selectedRelationTypes], clearSelection, { deep: true })

let graphRequest = 0
let graphAbort = null
const expanding = new Set()
const NODE_LIMIT = 200
const EDGE_LIMIT = 400

function mergeSubgraph(data, replace = false) {
  const nodeMap = new Map((replace ? [] : allNodes.value).map(n => [n.id, n]))
  const matched = new Set(data.matched_ids)
  for (const entity of data.nodes) {
    if (nodeMap.has(entity.id)) {
      if (matched.has(entity.id)) nodeMap.get(entity.id).isMatched = true
      continue
    }
    if (nodeMap.size >= NODE_LIMIT) { truncated.value = true; break }
    nodeMap.set(entity.id, {
      id: entity.id, name: entity.name, type: entity.entity_type, entity, isMatched: matched.has(entity.id),
    })
  }
  const edgeMap = new Map((replace ? [] : allEdges.value).map(e => [e.id, e]))
  for (const edge of data.edges) {
    if (edgeMap.has(edge.id) || !nodeMap.has(edge.source_id) || !nodeMap.has(edge.target_id)) continue
    if (edgeMap.size >= EDGE_LIMIT) { truncated.value = true; break }
    edgeMap.set(edge.id, {
      id: edge.id, source: nodeMap.get(edge.source_id), target: nodeMap.get(edge.target_id), type: edge.relation_type,
    })
  }
  truncated.value ||= data.truncated
  // Preserve the current zoom and manual positions when an expansion yields no new edges.
  if (!replace && nodeMap.size === allNodes.value.length && edgeMap.size === allEdges.value.length) return
  const groups = new Map()
  for (const edge of edgeMap.values()) {
    const key = [edge.source.id, edge.target.id].sort((a, b) => a - b).join(':')
    if (!groups.has(key)) groups.set(key, [])
    groups.get(key).push(edge)
  }
  for (const group of groups.values()) {
    group.sort((a, b) => a.id - b.id)
    group.forEach((edge, i) => {
      const offset = (i - (group.length - 1) / 2) * Math.min(60, 240 / group.length)
      edge.curve = offset * (edge.source.id <= edge.target.id ? 1 : -1)
    })
  }
  allNodes.value = [...nodeMap.values()]
  allEdges.value = [...edgeMap.values()]
}

async function loadGraphData() {
  const request = ++graphRequest
  graphAbort?.abort()
  graphAbort = new AbortController()
  expanding.clear()
  loading.value = true
  loadError.value = ''
  truncated.value = false
  panel.value = ''
  detailId.value = null
  showAll.value = false
  clearSelection()
  clearFilters()
  allNodes.value = []
  allEdges.value = []
  try {
    const data = await api.getSubgraph({
      q: props.query, entity_type: props.entityType, kb_id: props.kbId,
      file_id: props.fileId, limit: Math.max(1, Math.min(NODE_LIMIT, props.maxNodes)),
    }, graphAbort.signal)
    if (request === graphRequest) mergeSubgraph(data, true)
  } catch (error) {
    if (request === graphRequest && error.name !== 'AbortError') loadError.value = error.message
  } finally {
    if (request === graphRequest) loading.value = false
  }
}
function reload() {
  explorer.value.focus({ preventScroll: true })
  emit('refresh')
  loadGraphData()
}
async function expandNode(node) {
  if (!node || expanding.has(node.id)) return
  if (allNodes.value.length >= NODE_LIMIT || allEdges.value.length >= EDGE_LIMIT) { truncated.value = true; return }
  const request = graphRequest
  expanding.add(node.id)
  loadError.value = ''
  try {
    const data = await api.getSubgraph({ node_id: node.id, kb_id: props.kbId, file_id: props.fileId, limit: 1 }, graphAbort?.signal)
    if (request === graphRequest) mergeSubgraph(data)
  } catch (error) {
    if (request === graphRequest && error.name !== 'AbortError') loadError.value = error.message
  } finally {
    if (request === graphRequest) expanding.delete(node.id)
  }
}
function selectNode(node) {
  selectedNode.value = node
  selectedEdge.value = null
  if (truncated.value || props.query || props.entityType) expandNode(node)
}
let evidenceRequest = 0
async function selectEdge(edge, fromNode = false) {
  if (fromNode) inspector.value?.focus({ preventScroll: true })
  if (!fromNode) selectedNode.value = null
  selectedEdge.value = edge
  const request = ++evidenceRequest
  const current = () => request === evidenceRequest && selectedEdge.value?.id === edge.id
  edgeEvidence.value = []
  evidenceLoading.value = true
  evidenceError.value = ''
  try {
    const data = await api.getEdgeEvidence(edge.id, graphAbort?.signal)
    if (current()) edgeEvidence.value = data
  } catch (error) {
    if (current() && error.name !== 'AbortError') evidenceError.value = error.message
  } finally {
    if (current()) evidenceLoading.value = false
  }
}

onMounted(() => {
  loadGraphData()
  document.addEventListener('pointerdown', outsidePanel)
})
onBeforeUnmount(() => {
  ++graphRequest
  graphAbort?.abort()
  document.removeEventListener('pointerdown', outsidePanel)
})
watch(() => [props.kbId, props.fileId, props.query, props.entityType, props.maxNodes], loadGraphData)
</script>

<template>
  <div ref="explorer" class="graph-explorer" tabindex="-1" @keydown.esc="dismiss">
    <div v-if="allNodes.length" class="graph-toolbar">
      <label class="graph-search">
        <GraphIcon name="search" />
        <input v-model="searchQuery" type="search" aria-label="搜索图谱中的实体" placeholder="搜索实体" />
      </label>
      <button type="button" class="graph-tool filter-button" data-graph-panel="filters"
        :class="{ active: panel === 'filters' || activeFilterCount }"
        :aria-expanded="panel === 'filters'" aria-label="筛选" title="筛选" @click="togglePanel('filters')">
        <GraphIcon name="filter" />
        <b v-if="activeFilterCount">{{ activeFilterCount }}</b>
      </button>
      <button type="button" class="graph-tool" aria-label="重置" title="重置图谱并重新加载" @click="reload">
        <GraphIcon name="reset" />
      </button>
      <IconButton v-if="filtered" :icon="FilterX" class="graph-clear" label="清除筛选" @click="resetFilters" />
      <div v-if="overview" class="graph-scope" role="group" aria-label="图谱范围">
        <button type="button" :aria-pressed="!showAll && !focused" @click="changeView(false)"
          :aria-label="`核心节点 ${overview.nodes.length}`"
          :title="`核心节点 · ${overview.nodes.length} 个实体 · ${overview.edges.length} 条关系`">
          <Focus :size="16" aria-hidden="true" /><span>{{ overview.nodes.length }}</span>
        </button>
        <button type="button" :aria-pressed="showAll && !focused" @click="changeView(true)"
          :aria-label="`${truncated ? '已加载' : '全图'} ${nodes.length}`"
          :title="truncated ? '已加载的节点' : '全图'">
          <GraphIcon name="graph" /><span>{{ nodes.length }}</span>
        </button>
      </div>
      <button type="button" class="graph-tool graph-label-toggle" role="switch" :aria-checked="labelsVisible"
        :class="{ active: labelsVisible }" aria-label="关系标签"
        :title="labelsVisible ? '隐藏关系标签' : '显示关系标签'"
        :disabled="!visible.edges.length" @click="toggleLabels">
        <Tag :size="17" aria-hidden="true" />
      </button>
    </div>

    <section v-if="panel === 'filters' || panel === 'legend'" class="graph-popover graph-filters" :class="{ above: panel === 'legend' }">
      <header>
        <h4>{{ panel === 'filters' ? '筛选图谱' : '图例' }}</h4>
        <IconButton v-if="filtered" :icon="FilterX" class="graph-clear" label="清除筛选" @click="resetFilters" />
        <button type="button" class="graph-action" aria-label="收起面板" title="收起面板" @click="closePanel"><GraphIcon name="close" /></button>
      </header>
      <template v-if="panel === 'legend'">
        <button type="button" role="switch" class="label-switch" :aria-checked="colorByType"
          @click="colorByType = !colorByType">按类型着色<span aria-hidden="true"></span></button>
      </template>
      <h5>实体类型</h5>
      <div class="graph-chips">
        <button v-for="item in availableEntityTypes" :key="item.type" type="button" class="graph-chip"
          :aria-pressed="selectedEntityTypes.includes(item.type)" @click="toggle(selectedEntityTypes, item.type)">
          <i v-if="colorByType" class="graph-dot" :style="{ color: color(item.type) }"></i>{{ item.label }} <b>{{ item.count }}</b>
        </button>
      </div>
      <template v-if="availableRelationTypes.length">
        <h5>关系类型</h5>
        <div class="graph-chips">
          <button v-for="item in availableRelationTypes" :key="item.type" type="button" class="graph-chip"
            :aria-pressed="selectedRelationTypes.includes(item.type)" @click="toggle(selectedRelationTypes, item.type)">
            {{ item.label }} <b>{{ item.count }}</b>
          </button>
        </div>
      </template>
    </section>
    <div v-if="truncated || filtered || (loadError && allNodes.length)" class="graph-notice" role="status">
      <span v-if="loadError" class="graph-failure">{{ loadError }}</span>
      <span v-if="truncated">部分图谱</span>
      <span>{{ visible.nodes.length }} 个实体 · {{ visible.edges.length }} 条关系</span>
    </div>

    <div class="graph-workspace">
      <GraphCanvas v-if="visible.nodes.length" ref="canvas" :nodes="visible.nodes" :edges="visible.edges"
        :center-id="focused ? selectedNode.id : null"
        :ranked="visible === overview"
        :selected-node="selectedEdge ? null : selectedNode" :selected-edge="selectedEdge"
        :show-relations="labelsVisible" :color-by-type="colorByType"
        @node="selectNode" @edge="selectEdge($event, !!focused)" @clear="clearSelection" />

      <div v-else class="graph-empty" role="status">
        <div class="graph-emblem" :class="{ loading }"><GraphIcon :name="filtered ? 'search' : 'graph'" /></div>
        <h3 v-if="loading">正在加载知识图谱…</h3>
        <template v-else-if="loadError">
          <h3>{{ loadError }}</h3>
          <IconButton :icon="RefreshCw" label="重新加载" class="secondary-button" @click="reload" />
        </template>
        <template v-else-if="filtered">
          <h3>无匹配实体</h3>
          <IconButton :icon="FilterX" label="清除筛选" class="secondary-button" @click="resetFilters" />
        </template>
        <template v-else>
          <h3>暂无图谱数据</h3>
        </template>
      </div>

      <aside v-if="selectedNode || selectedEdge" ref="inspector" class="graph-inspector" tabindex="-1" aria-live="polite">
        <header>
          <button v-if="selectedEdge && selectedNode" class="graph-action" type="button" aria-label="返回节点详情" title="返回节点详情" @click="inspector.focus(); selectedEdge = null">
            <GraphIcon name="incoming" />
          </button>
          <h4>{{ selectedEdge ? '关系来源' : focused ? '直接关联' : '节点详情' }}</h4>
          <template v-if="!selectedEdge && pages > 1">
            <button type="button" class="graph-action" aria-label="上一组关联" title="上一组关联" :disabled="!page" @click="page--">
              <GraphIcon name="incoming" />
            </button>
            <span class="graph-page tabular-nums" :aria-label="'第 ' + (page + 1) + ' 组，共 ' + pages + ' 组'">
              {{ page + 1 }} / {{ pages }}
            </span>
            <button type="button" class="graph-action" aria-label="下一组关联" title="下一组关联" :disabled="page === pages - 1" @click="page++">
              <GraphIcon name="outgoing" />
            </button>
          </template>
          <button type="button" class="graph-action" :aria-label="selectedEdge ? '关闭证据卡片' : '关闭节点详情'" title="关闭" @click="clearSelection">
            <GraphIcon name="close" />
          </button>
        </header>
        <template v-if="selectedEdge">
          <div class="graph-statement">
            <b><i class="graph-dot" :style="{ color: nodeColor(selectedEdge.source) }"></i>{{ selectedEdge.source.name }}</b>
            <span><GraphIcon name="outgoing" />{{ relationLabel(selectedEdge.type) }}</span>
            <b><i class="graph-dot" :style="{ color: nodeColor(selectedEdge.target) }"></i>{{ selectedEdge.target.name }}</b>
          </div>
          <p v-if="evidenceLoading" class="graph-hint">正在加载来源…</p>
          <p v-else-if="evidenceError" class="graph-failure">{{ evidenceError }}
            <IconButton :icon="RefreshCw" label="重试" class="compact" @click="selectEdge(selectedEdge, true)" />
          </p>
          <p v-else-if="!edgeEvidence.length" class="graph-hint">暂无原文证据</p>
          <article v-for="(item, i) in edgeEvidence" :key="i" class="graph-quote">
            <h5><GraphIcon name="file" />{{ item.filename }}</h5>
            <blockquote>{{ item.context }}</blockquote>
          </article>
        </template>
        <template v-else>
          <h3 class="graph-node-name">{{ selectedNode.name }}</h3>
          <p class="graph-node-type"><i class="graph-dot" :style="{ color: nodeColor(selectedNode) }"></i>{{ entityLabel(selectedNode.type) }}</p>
          <dl v-if="!focused" class="graph-identifiers">
            <dt>实体 ID</dt><dd>{{ selectedNode.id }}</dd>
            <template v-if="selectedNode.entity.file_id"><dt>文件 ID</dt><dd>{{ selectedNode.entity.file_id }}</dd></template>
          </dl>
          <button type="button" class="graph-details-link" @click="detailId = selectedNode.id">实体详情 <GraphIcon name="outgoing" /></button>
          <h5 class="graph-neighbor-heading">
            <template v-if="pages > 1">本组关系 <b>{{ connections.length }} / {{ focused.edges.length }}</b></template>
            <template v-else>当前关系 <b>{{ connections.length }}</b></template>
          </h5>
          <button v-for="{edge, outgoing, other} in connections" :key="edge.id" type="button"
            class="graph-neighbor" :title="'查看关系来源 · ' + other.name" @click="selectEdge(edge, true)">
            <i class="graph-dot" :style="{ color: nodeColor(other) }"></i>
            <strong>{{ other.name }}</strong>
            <GraphIcon :name="outgoing ? 'outgoing' : 'incoming'" />
            <span>{{ relationLabel(edge.type) }}</span>
          </button>
        </template>
      </aside>
    </div>

    <div v-if="allNodes.length" class="graph-footer">
      <div class="graph-legend">
        <button type="button" class="graph-action" data-graph-panel="legend" :aria-expanded="panel === 'legend'"
          aria-label="图例" title="图例" @click="togglePanel('legend')">
          <GraphIcon name="layers" />
        </button>
        <button v-for="item in availableEntityTypes.slice(0, 5)" :key="item.type"
          class="legend-type" type="button" :aria-pressed="selectedEntityTypes.includes(item.type)"
          :title="'筛选' + item.label + ' · ' + item.count + ' 个实体'" @click="toggle(selectedEntityTypes, item.type)">
          <i v-if="colorByType" class="graph-dot" :style="{ color: color(item.type) }"></i>{{ item.label }}
          <span v-if="!colorByType" class="tabular-nums">{{ item.count }}</span>
        </button>
        <button v-if="availableEntityTypes.length > 5" data-graph-panel type="button" aria-label="更多实体类型" title="更多实体类型"
          class="graph-more" @click="togglePanel('legend')">+{{ availableEntityTypes.length - 5 }}</button>
      </div>

      <button type="button" class="graph-tool graph-help" data-graph-panel="help" aria-label="操作提示"
        title="操作提示" :aria-expanded="panel === 'help'" @click="togglePanel('help')"><GraphIcon name="help" /></button>
      <div class="graph-zoom">
        <button type="button" class="graph-action" title="缩小" aria-label="缩小"
          :disabled="!canvas || canvas.scale <= canvas.minScale" @click="canvas.zoom(1 / 1.2)"><GraphIcon name="minus" /></button>
        <span class="tabular-nums">{{ Math.round((canvas?.scale ?? 1) * 100) }}%</span>
        <button type="button" class="graph-action" title="放大" aria-label="放大"
          :disabled="!canvas || canvas.scale >= canvas.maxScale" @click="canvas.zoom(1.2)"><GraphIcon name="plus" /></button>
        <button type="button" class="graph-action" title="适应屏幕" aria-label="适应屏幕"
          :disabled="!canvas" @click="canvas.fit()"><GraphIcon name="fit" /></button>
      </div>
    </div>
    <section v-if="panel === 'help'" class="graph-popover graph-guide">
      <header>
        <h4>操作提示</h4>
        <button type="button" class="graph-action" aria-label="关闭操作提示" title="关闭操作提示" @click="closePanel"><GraphIcon name="close" /></button>
      </header>
      <dl>
        <template v-if="overview">
          <dt>核心节点</dt><dd>优先展示连接较多的实体和分支</dd>
          <dt>点击节点</dt><dd>只看直接关联，按 Esc 返回</dd>
        </template>
        <template v-else><dt>点击实体</dt><dd>展开关联，查看详情</dd></template>
        <dt>打开关系标签</dt><dd>点击标签查看原文证据</dd>
        <dt>拖动实体</dt><dd>调整位置</dd>
        <dt>拖动画布</dt><dd>平移视图</dd>
        <dt>滚轮或双指捏合</dt><dd>缩放视图</dd>
        <dt>聚焦实体后</dt><dd>方向键切换，回车选中</dd>
      </dl>
    </section>
    <EntityDetail v-if="detailId != null" :entity-id="detailId" @close="detailId = null" />
  </div>
</template>
