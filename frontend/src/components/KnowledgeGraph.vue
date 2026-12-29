<script setup>
import { ref, computed, watch } from 'vue'
import { vDialog } from '../dialog'
import { api } from '../api.js'
import { entityColor, entityLabel } from '../graphTypes.js'
import { theme } from '../theme.js'
import { RefreshCw, Search } from '@lucide/vue'
import IconButton from './IconButton.vue'
import GraphIcon from './GraphIcon.vue'
import EntityDetail from './EntityDetail.vue'
import GraphVisualization from './GraphVisualization.vue'

const props = defineProps({
  kbId: { type: [Number, String], default: null },
  fileId: { type: [Number, String], default: null },
  title: { type: String, default: '知识图谱' },
  subtitle: { type: String, default: '' },
  maxNodes: { type: Number, default: null },
})
const emit = defineEmits(['close'])

const entities = ref([])
const stats = ref(null)
const graphLimit = ref(null)
const loading = ref(false)
const statsError = ref('')
const entityError = ref('')
const searchQuery = ref('')
const selectedEntityType = ref('')
const selectedEntity = ref(null)
const revision = ref(0)
const viewMode = ref('graph')
const fullscreen = ref(false)

const entityTypes = computed(() =>
  Object.entries(stats.value?.entity_types || {}).map(([type, count]) => ({
    type,
    count,
    label: entityLabel(type),
  })).sort((a, b) => b.count - a.count || a.label.localeCompare(b.label, 'zh-CN')),
)
const summary = computed(() => [
  { label: '实体', value: stats.value?.node_count },
  { label: '关系', value: stats.value?.edge_count },
  {
    label: '实体类型',
    value: Object.keys(stats.value?.entity_types || {}).length,
  },
  {
    label: '关系类型',
    value: Object.keys(stats.value?.relation_types || {}).length,
  },
])
const buildStatus = computed(
  () =>
    ({
      running: '正在构建图谱',
      completed: '图谱已构建',
      failed: '图谱构建失败',
    })[stats.value?.build?.status] || '',
)
const color = type => entityColor(type, theme.value === 'dark')

const loadStats = async (signal) => {
  try {
    const result = await api.getGraphStats(props.kbId, props.fileId, signal)
    if (signal.aborted) return
    stats.value = result
    // Load the entire scope when it fits in one request. Larger collections
    // need spare capacity for the neighbors returned during exploration.
    graphLimit.value = result.node_count <= 200 ? 200 : 100
  } catch (e) {
    if (!signal.aborted) {
      statsError.value = e?.message || '加载图谱统计失败'
      graphLimit.value = 100
    }
  }
}

let entityRequest
const loadEntities = async () => {
  entityRequest?.abort()
  entityRequest = new AbortController()
  const { signal } = entityRequest
  entityError.value = ''
  loading.value = true
  try {
    const result = await api.searchEntities(
      searchQuery.value || null,
      selectedEntityType.value || null,
      props.kbId,
      200,
      props.fileId,
      signal,
    )
    if (!signal.aborted) entities.value = result
  } catch (e) {
    if (!signal.aborted) entityError.value = e?.message || '加载实体失败'
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

const handleEntityTypeFilter = (type) => {
  selectedEntityType.value = selectedEntityType.value === type ? '' : type
  loadEntities()
}

const formatDate = timestamp => timestamp ? new Date(timestamp * 1000).toLocaleString('zh-CN') : '—'

watch(
  () => [props.kbId, props.fileId, revision.value],
  ([kbId, fileId], previous, onCleanup) => {
    const controller = new AbortController()
    onCleanup(() => {
      controller.abort()
      entityRequest?.abort()
    })
    selectedEntity.value = null
    if (previous?.[0] !== kbId || previous?.[1] !== fileId) graphLimit.value = null
    searchQuery.value = ''
    selectedEntityType.value = ''
    stats.value = null
    statsError.value = ''
    entities.value = []
    loadStats(controller.signal)
    loadEntities()
  },
  { immediate: true },
)
</script>

<template>
  <Teleport to="body">
    <div
      class="upload-overlay graph-overlay"
      :class="{ 'is-fullscreen': fullscreen }"
      @click.self="emit('close')"
      @keydown.esc="emit('close')"
    >
      <section
        v-dialog
        class="graph-dialog"
        :class="{ 'is-fullscreen': fullscreen }"
        role="dialog"
        aria-modal="true"
        :aria-label="title"
      >
        <header class="graph-heading">
          <div class="graph-identity">
            <h2 class="eyebrow graph-kicker"><GraphIcon name="orbit" width="19" height="19" />{{ title }}</h2>
            <p v-if="subtitle" :title="subtitle">{{ subtitle }}</p>
          </div>
          <div class="graph-summary tabular-nums">
            <span v-for="item in summary" :key="item.label">
              <b>{{ stats ? item.value : '—' }}</b>{{ item.label }}
            </span>
          </div>
          <div class="graph-view-toggle" role="group" aria-label="图谱视图">
            <button type="button" :aria-pressed="viewMode === 'graph'" aria-label="图谱" title="图谱" @click="viewMode = 'graph'">
              <GraphIcon name="graph" />
            </button>
            <button type="button" :aria-pressed="viewMode === 'list'" aria-label="实体列表" title="实体列表" @click="viewMode = 'list'">
              <GraphIcon name="list" />
            </button>
          </div>
          <div class="graph-heading-actions">
            <button type="button" class="graph-action" :title="fullscreen ? '退出全屏' : '全屏查看'"
              :aria-label="fullscreen ? '退出全屏' : '全屏查看'" @click="fullscreen = !fullscreen">
              <GraphIcon :name="fullscreen ? 'shrink' : 'expand'" />
            </button>
            <button type="button" class="graph-action" aria-label="关闭知识图谱" title="关闭" @click="emit('close')">
              <GraphIcon name="close" />
            </button>
          </div>
        </header>
        <p v-if="buildStatus" class="graph-build-status" :class="{ 'graph-failure': stats?.build?.status === 'failed' }">{{ buildStatus }}</p>
        <p v-if="statsError" class="inline-error">{{ statsError }}</p>

        <p v-if="!graphLimit && viewMode === 'graph'" class="graph-empty" role="status">正在加载知识图谱…</p>
        <GraphVisualization v-if="graphLimit" v-show="viewMode === 'graph'"
          :kb-id="kbId" :file-id="fileId" :max-nodes="maxNodes ?? graphLimit"
          @refresh="revision++" />

        <section v-if="viewMode === 'list'" class="graph-list">
          <form class="graph-list-controls" @submit.prevent="loadEntities">
            <label class="graph-search">
              <GraphIcon name="search" />
              <input v-model="searchQuery" type="search" placeholder="搜索实体" aria-label="搜索实体名称" @input="!$event.target.value && loadEntities()" />
            </label>
            <IconButton :icon="Search" label="搜索实体" type="submit" class="secondary-button" />
          </form>
          <div v-if="entityTypes.length" class="graph-chips">
            <button type="button" class="graph-chip" :aria-pressed="!selectedEntityType"
              @click="handleEntityTypeFilter('')">全部 <b>{{ stats?.node_count }}</b></button>
            <button v-for="type in entityTypes" :key="type.type" type="button" class="graph-chip"
              :aria-pressed="selectedEntityType === type.type" @click="handleEntityTypeFilter(type.type)">
              <i class="graph-dot" :style="{ color: color(type.type) }"></i>{{ type.label }} <b>{{ type.count }}</b>
            </button>
          </div>
          <div v-if="entityError" class="graph-empty" role="alert">
            {{ entityError }}<IconButton :icon="RefreshCw" label="重试" class="secondary-button" @click="loadEntities" />
          </div>
          <p v-else-if="loading" class="graph-empty" role="status">正在加载实体…</p>
          <p v-else-if="!entities.length" class="graph-empty">
            {{ searchQuery || selectedEntityType ? '无匹配实体' : '暂无实体' }}
          </p>
          <div v-else class="graph-entity-list">
            <div class="graph-list-head" aria-hidden="true">
              <span>实体名称</span><span>实体类型</span><span class="graph-entity-date">创建时间</span>
            </div>
            <ul>
              <li v-for="entity in entities" :key="entity.id">
                <button type="button" class="graph-entity-row" @click="selectedEntity = entity">
                  <span class="graph-entity-name">
                    <i class="graph-dot" :style="{ color: color(entity.entity_type) }"></i>
                    <strong :title="entity.name">{{ entity.name }}</strong>
                  </span>
                  <span class="graph-entity-type" :style="{ '--tone': color(entity.entity_type) }">{{ entityLabel(entity.entity_type) }}</span>
                  <span class="graph-entity-date">{{ formatDate(entity.created_at) }}</span>
                  <GraphIcon name="right" />
                </button>
              </li>
            </ul>
          </div>
        </section>
      </section>
    </div>
    <EntityDetail v-if="selectedEntity" :entity-id="selectedEntity.id" @close="selectedEntity = null" />
  </Teleport>
</template>
