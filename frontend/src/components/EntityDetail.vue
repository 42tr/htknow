<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../api.js'
import { theme } from '../theme.js'
import { entityColor, entityLabel, relationLabel } from '../graphTypes.js'
import BaseModal from './BaseModal.vue'
import { RefreshCw } from '@lucide/vue'
import IconButton from './IconButton.vue'
import GraphIcon from './GraphIcon.vue'

const props = defineProps({ entityId: { type: Number, required: true } })
const emit = defineEmits(['close'])
const entity = ref(null)
const neighbors = ref([])
const mentions = ref([])
const loading = ref(true)
const error = ref('')
const color = type => entityColor(type, theme.value === 'dark')

async function loadEntityDetail() {
  loading.value = true
  error.value = ''
  try {
    const result = await api.getEntity(props.entityId)
    entity.value = result.entity
    neighbors.value = result.neighbors || []
    mentions.value = result.mentions || []
  } catch (err) {
    error.value = err?.message || '加载实体详情失败'
  } finally {
    loading.value = false
  }
}
onMounted(loadEntityDetail)
</script>

<template>
  <BaseModal :title="entity?.name || '实体详情'" size="lg" @close="emit('close')">
    <template #header>
      <div class="graph-title">
        <div class="graph-mark" :style="entity ? { color: color(entity.entity_type) } : {}">
          <GraphIcon name="graph" />
        </div>
        <div>
          <h2 :title="entity?.name">{{ entity?.name || '实体详情' }}</h2>
          <p v-if="entity">{{ entityLabel(entity.entity_type) }}</p>
        </div>
      </div>
    </template>
    <p v-if="loading" class="graph-empty" role="status">正在加载实体详情…</p>
    <div v-else-if="error" class="graph-empty graph-failure" role="alert">
      {{ error }}<IconButton :icon="RefreshCw" label="重试" class="secondary-button" @click="loadEntityDetail" />
    </div>
    <div v-else-if="entity" class="graph-detail">
      <dl>
        <div><dt>实体 ID</dt><dd>{{ entity.id }}</dd></div>
        <div v-if="entity.file_id"><dt>来源文件 ID</dt><dd>{{ entity.file_id }}</dd></div>
        <div v-if="entity.kb_id"><dt>知识库 ID</dt><dd>{{ entity.kb_id }}</dd></div>
      </dl>
      <section v-if="neighbors.length">
        <h3>关联实体 <span>{{ neighbors.length }}</span></h3>
        <ul>
          <li v-for="neighbor in neighbors" :key="neighbor.edge_id">
            <span class="direction" :title="neighbor.direction === 'outgoing' ? '出边' : '入边'">
              <GraphIcon :name="neighbor.direction === 'outgoing' ? 'outgoing' : 'incoming'" />
              <span class="sr-only">{{ neighbor.direction === 'outgoing' ? '出边' : '入边' }}</span>
              {{ relationLabel(neighbor.relation_type) }}
            </span>
            <span class="graph-entity-name">
              <i class="graph-dot" :style="{ color: color(neighbor.entity.entity_type) }"></i>
              {{ neighbor.entity.name }}
            </span>
            <span class="graph-entity-type" :style="{ '--tone': color(neighbor.entity.entity_type) }">
              {{ entityLabel(neighbor.entity.entity_type) }}
            </span>
          </li>
        </ul>
      </section>
      <section v-if="mentions.length">
        <h3>文档提及 <span>{{ mentions.length }}</span></h3>
        <article v-for="(mention, i) in mentions" :key="i" class="graph-quote">
          <h5><GraphIcon name="file" />{{ mention.filename }} <span>切片 #{{ mention.slice_id }}</span></h5>
          <blockquote>{{ mention.context }}</blockquote>
        </article>
      </section>
      <p v-if="!neighbors.length && !mentions.length" class="graph-empty">暂无关联实体与文档提及</p>
    </div>
  </BaseModal>
</template>

<style scoped>
.graph-detail {
  padding: 20px;
  font-size: 13px;
  overflow-wrap: anywhere;
}
dl {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(120px, 45%), 1fr));
  background: var(--color-surface-raised);
  border-radius: var(--radius-md);
  gap: 12px;
  padding: 16px;
}
dt, h3 span, h5 span, .direction { font-size: 12px; color: var(--color-text-secondary); }
dd { margin-top: 4px; font-weight: 550; font-variant-numeric: tabular-nums; }
h3 { font-size: 15px; font-weight: 600; margin: 22px 0 12px; }
h3 span { font-weight: 500; margin-left: 4px; }
ul { border: 1px solid var(--color-border); border-radius: var(--radius-md); }
li { display: grid; grid-template-columns: 24% 1fr auto; align-items: center; gap: 12px; padding: 13px; }
li + li { border-top: 1px solid var(--color-border-light); }
.direction { display: flex; align-items: center; gap: 7px; }
.direction svg { width: 16px; color: var(--color-primary); }
.graph-entity-type { max-width: 10em; }
.graph-quote h5 span { margin-left: auto; flex: none; }
@media (max-width: 560px) {
  .graph-detail { padding: 14px; }
  li { gap: 8px; padding: 12px 9px; grid-template-columns: 27% 1fr auto; }
  .graph-entity-type { max-width: 6em; }
}
</style>
