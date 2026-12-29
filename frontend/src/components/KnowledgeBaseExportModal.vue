<script setup>
import { Download, LoaderCircle, RefreshCw, X } from '@lucide/vue'
import IconButton from './IconButton.vue'
import { computed, ref, watch } from 'vue'
import { api } from '../api'
import BaseModal from './BaseModal.vue'
import ExportRecordPanel from './ExportRecordPanel.vue'
import KnowledgeBaseExportTreeNode from './KnowledgeBaseExportTreeNode.vue'

const props = defineProps({
  show: Boolean,
  records: { type: Array, default: () => [] },
})

const emit = defineEmits(['close', 'exported', 'clear-records'])
const tree = ref([])
const selected = ref(new Map())
const loading = ref(false)
const exporting = ref(false)
const error = ref('')
const includeChildren = ref(false)

const selectedCount = computed(() => selected.value.size)
const selectedIds = computed(() => Array.from(selected.value.keys()))
const selectedNames = computed(() => Array.from(selected.value.values()).map((kb) => kb.name))

const loadTree = async () => {
  loading.value = true
  error.value = ''
  try {
    tree.value = await api.getKnowledgeBaseTree()
  } catch (err) {
    error.value = err?.message || '加载知识库目录失败'
  } finally {
    loading.value = false
  }
}

const toggle = (kb) => {
  const next = new Map(selected.value)
  if (next.has(kb.id)) next.delete(kb.id)
  else next.set(kb.id, { id: kb.id, name: kb.name })
  selected.value = next
}

const clearSelection = () => {
  selected.value = new Map()
}

const handleExport = async () => {
  if (selectedCount.value === 0 || exporting.value) return
  exporting.value = true
  error.value = ''
  try {
    const result = await api.exportKnowledgeBases(selectedIds.value, includeChildren.value)
    emit('exported', result)
    clearSelection()
  } catch (err) {
    error.value = err?.message || '导出知识库失败'
  } finally {
    exporting.value = false
  }
}

watch(
  () => props.show,
  (show) => {
    if (show && tree.value.length === 0 && !loading.value) loadTree()
  },
)
</script>

<template>
  <BaseModal
    :show="show"
    title="导出知识库"
    size="xl"
    :close-disabled="exporting"
    @close="emit('close')"
  >
    <div class="grid min-h-0 lg:grid-cols-[minmax(0,1.1fr)_minmax(280px,0.9fr)]">
      <div class="min-h-0 border-b border-slate-200 p-5 lg:border-b-0 lg:border-r sm:p-6">
        <div class="mb-4 flex items-center justify-between gap-3">
          <p class="text-xs font-semibold tracking-wide text-slate-500">知识库目录</p>
          <IconButton :icon="RefreshCw" label="刷新目录" class="compact" @click="loadTree" />
        </div>
        <div v-if="loading" class="flex h-48 items-center justify-center text-sm text-slate-400">
          <LoaderCircle class="animate-spin" aria-label="加载目录" />
        </div>
        <p v-else-if="error && tree.length === 0" class="inline-error">{{ error }}</p>
        <div v-else class="max-h-[320px] space-y-1 overflow-y-auto pr-2 lg:max-h-[420px]">
          <KnowledgeBaseExportTreeNode
            v-for="node in tree"
            :key="node.id"
            :node="node"
            :selected="selected"
            @toggle="toggle"
          />
          <p v-if="tree.length === 0" class="py-10 text-center text-sm text-slate-400">
            暂无可导出的知识库
          </p>
        </div>
      </div>

      <aside class="min-h-0 bg-slate-50/60 p-5 sm:p-6">
        <label class="flex items-center gap-2 text-sm text-slate-700">
          <input v-model="includeChildren" type="checkbox" class="h-4 w-4 rounded border-slate-300" />
          包含子知识库
        </label>
        <div class="mt-4 flex items-center gap-2 text-sm">
          <span class="font-semibold text-slate-800 mr-auto">已选 {{ selectedCount }}</span>
          <IconButton v-if="selectedCount" :icon="X" label="清空选择" :disabled="exporting" @click="clearSelection" />
          <IconButton
            :icon="Download"
            class="primary-button"
            :label="`导出 ${selectedCount} 个知识库`"
            :disabled="!selectedCount || exporting"
            :busy="exporting"
            @click="handleExport"
          />
        </div>
        <p v-if="selectedCount" class="mt-2 line-clamp-2 text-xs text-slate-500">
          {{ selectedNames.join('、') }}
        </p>
        <p v-if="error && tree.length" role="alert" class="inline-error mt-4">{{ error }}</p>
      </aside>
    </div>

    <div class="border-t border-slate-200 px-5 py-4 sm:px-6">
      <ExportRecordPanel :records="records" @clear="emit('clear-records')" />
    </div>
  </BaseModal>
</template>

<style scoped>
:deep(.mt-8) { margin-top: 0; }
</style>
