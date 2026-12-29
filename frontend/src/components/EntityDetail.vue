<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../api.js'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  entityId: {
    type: Number,
    required: true,
  },
})

const emit = defineEmits(['close'])

const entityDetail = ref(null)
const loading = ref(false)
const error = ref('')

const COLOR_STYLES = {
  blue: { iconBg: 'bg-blue-100 text-blue-700', badge: 'bg-blue-100 text-blue-700' },
  purple: { iconBg: 'bg-purple-100 text-purple-700', badge: 'bg-purple-100 text-purple-700' },
  green: { iconBg: 'bg-emerald-100 text-emerald-700', badge: 'bg-emerald-100 text-emerald-700' },
  orange: { iconBg: 'bg-orange-100 text-orange-700', badge: 'bg-orange-100 text-orange-700' },
  pink: { iconBg: 'bg-pink-100 text-pink-700', badge: 'bg-pink-100 text-pink-700' },
  cyan: { iconBg: 'bg-cyan-100 text-cyan-700', badge: 'bg-cyan-100 text-cyan-700' },
  yellow: { iconBg: 'bg-amber-100 text-amber-700', badge: 'bg-amber-100 text-amber-700' },
  indigo: { iconBg: 'bg-indigo-100 text-indigo-700', badge: 'bg-indigo-100 text-indigo-700' },
  gray: { iconBg: 'bg-slate-100 text-slate-600', badge: 'bg-slate-100 text-slate-600' },
}

const entityTypeMap = {
  person: { label: '人物', icon: '人', color: 'blue' },
  organization: { label: '组织', icon: '组织', color: 'purple' },
  location: { label: '地点', icon: '地', color: 'green' },
  date: { label: '日期', icon: '日', color: 'orange' },
  product: { label: '产品', icon: '品', color: 'pink' },
  technology: { label: '技术', icon: '技', color: 'cyan' },
  concept: { label: '概念', icon: '概', color: 'yellow' },
  api: { label: 'API', icon: 'API', color: 'indigo' },
}

const relationTypeMap = {
  cooccurs: { label: '共现', icon: '共', color: 'blue' },
  isa: { label: '是一种', icon: '类', color: 'purple' },
  partof: { label: '部分', icon: '部', color: 'green' },
  hasproperty: { label: '具有属性', icon: '属', color: 'orange' },
  dependson: { label: '依赖于', icon: '依', color: 'pink' },
  relatedto: { label: '相关', icon: '关', color: 'cyan' },
  contains: { label: '包含', icon: '含', color: 'indigo' },
  mentionedin: { label: '提及于', icon: '提', color: 'yellow' },
}

const getEntityTypeInfo = (type) => {
  const info = entityTypeMap[type] || { label: type, icon: '·', color: 'gray' }
  return { ...info, style: COLOR_STYLES[info.color] || COLOR_STYLES.gray }
}

const getRelationTypeInfo = (type) => {
  const info = relationTypeMap[type] || { label: type, icon: '·', color: 'gray' }
  return { ...info, style: COLOR_STYLES[info.color] || COLOR_STYLES.gray }
}

const loadEntityDetail = async () => {
  loading.value = true
  error.value = ''
  try {
    entityDetail.value = await api.getEntity(props.entityId)
  } catch (err) {
    error.value = err?.message || '加载实体详情失败'
  } finally {
    loading.value = false
  }
}

onMounted(loadEntityDetail)
</script>

<template>
  <BaseModal
    :title="entityDetail?.entity.name || '实体详情'"
    :subtitle="entityDetail ? getEntityTypeInfo(entityDetail.entity.entity_type).label : ''"
    size="xl"
    @close="emit('close')"
  >
    <template #header>
      <div class="flex items-center gap-3 min-w-0">
        <div
          v-if="entityDetail"
          :class="[
            'w-10 h-10 rounded-xl flex items-center justify-center shrink-0 text-sm font-semibold',
            getEntityTypeInfo(entityDetail.entity.entity_type).style.iconBg,
          ]"
        >
          {{ getEntityTypeInfo(entityDetail.entity.entity_type).icon }}
        </div>
        <div class="min-w-0">
          <h2 class="truncate">{{ entityDetail?.entity.name || '加载中...' }}</h2>
          <p v-if="entityDetail">
            {{ getEntityTypeInfo(entityDetail.entity.entity_type).label }}
          </p>
        </div>
      </div>
    </template>

    <div v-if="loading" class="p-8 text-center">
      <div class="inline-block animate-spin rounded-full h-8 w-8 border-b-2 border-blue-500"></div>
      <p class="mt-2 text-sm text-slate-500">加载中...</p>
    </div>

    <div v-else-if="error" class="p-8 text-center">
      <p class="text-sm text-red-600 mb-3">{{ error }}</p>
      <button type="button" class="secondary-button" @click="loadEntityDetail">重试</button>
    </div>

    <div v-else-if="entityDetail" class="p-6 space-y-6">
      <!-- 基本信息 -->
      <div class="bg-slate-50 rounded-xl p-4">
        <h3 class="text-sm font-semibold text-slate-700 mb-3">基本信息</h3>
        <div class="grid grid-cols-2 gap-4">
          <div>
            <p class="text-xs text-slate-500">实体 ID</p>
            <p class="text-sm font-medium text-slate-800">{{ entityDetail.entity.id }}</p>
          </div>
          <div>
            <p class="text-xs text-slate-500">实体类型</p>
            <p class="text-sm font-medium text-slate-800">
              {{ getEntityTypeInfo(entityDetail.entity.entity_type).label }}
            </p>
          </div>
          <div v-if="entityDetail.entity.file_id">
            <p class="text-xs text-slate-500">来源文件 ID</p>
            <p class="text-sm font-medium text-slate-800">{{ entityDetail.entity.file_id }}</p>
          </div>
          <div v-if="entityDetail.entity.kb_id">
            <p class="text-xs text-slate-500">知识库 ID</p>
            <p class="text-sm font-medium text-slate-800">{{ entityDetail.entity.kb_id }}</p>
          </div>
        </div>
      </div>

      <!-- 关联实体 -->
      <div v-if="entityDetail.neighbors && entityDetail.neighbors.length > 0">
        <h3 class="text-sm font-semibold text-slate-700 mb-3 flex items-center gap-2">
          <span>关联实体 ({{ entityDetail.neighbors.length }})</span>
        </h3>
        <div class="space-y-2">
          <div
            v-for="neighbor in entityDetail.neighbors"
            :key="neighbor.edge_id"
            class="bg-white border border-slate-200 rounded-lg p-4 hover:border-blue-300 transition-colors"
          >
            <div class="flex items-center gap-3">
              <div
                :class="[
                  'w-10 h-10 rounded-lg flex items-center justify-center shrink-0 text-sm font-semibold',
                  getEntityTypeInfo(neighbor.entity.entity_type).style.iconBg,
                ]"
              >
                {{ getEntityTypeInfo(neighbor.entity.entity_type).icon }}
              </div>
              <div class="flex-1 min-w-0">
                <div class="flex flex-wrap items-center gap-2">
                  <h4 class="font-medium text-slate-800">{{ neighbor.entity.name }}</h4>
                  <span
                    :class="[
                      'px-2 py-0.5 text-xs rounded-full',
                      getEntityTypeInfo(neighbor.entity.entity_type).style.badge,
                    ]"
                  >
                    {{ getEntityTypeInfo(neighbor.entity.entity_type).label }}
                  </span>
                </div>
                <div class="flex flex-wrap items-center gap-2 mt-1">
                  <span
                    :class="[
                      'px-2 py-0.5 text-xs rounded-full flex items-center gap-1',
                      getRelationTypeInfo(neighbor.relation_type).style.badge,
                    ]"
                  >
                    <span>{{ getRelationTypeInfo(neighbor.relation_type).icon }}</span>
                    <span>{{ getRelationTypeInfo(neighbor.relation_type).label }}</span>
                  </span>
                  <span class="text-xs text-slate-400">
                    {{ neighbor.direction === 'outgoing' ? '→ 出边' : '← 入边' }}
                  </span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- 文档提及 -->
      <div v-if="entityDetail.mentions && entityDetail.mentions.length > 0">
        <h3 class="text-sm font-semibold text-slate-700 mb-3">
          文档提及 ({{ entityDetail.mentions.length }})
        </h3>
        <div class="space-y-2">
          <div
            v-for="(mention, index) in entityDetail.mentions"
            :key="`${mention.file_id}:${mention.slice_id}:${index}`"
            class="bg-slate-50 rounded-lg p-4 border border-slate-200"
          >
            <div class="flex items-start gap-2 mb-2">
              <span class="text-xs font-medium text-blue-600">{{ mention.filename }}</span>
              <span class="text-xs text-slate-400">切片 ID: {{ mention.slice_id }}</span>
            </div>
            <p class="text-sm text-slate-700 leading-relaxed">
              {{ mention.context }}
            </p>
          </div>
        </div>
      </div>

      <!-- 空状态 -->
      <div
        v-if="(!entityDetail.neighbors || entityDetail.neighbors.length === 0) && (!entityDetail.mentions || entityDetail.mentions.length === 0)"
        class="empty-state"
      >
        暂无关联实体与文档提及
      </div>
    </div>
  </BaseModal>
</template>
