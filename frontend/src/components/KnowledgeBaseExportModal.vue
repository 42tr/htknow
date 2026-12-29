<script setup>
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
    subtitle="从目录树中选择需要导出的知识库"
    size="xl"
    :close-disabled="exporting"
    @close="emit('close')"
  >
    <div class="grid min-h-0 lg:grid-cols-[minmax(0,1.1fr)_minmax(280px,0.9fr)]">
      <div class="min-h-0 border-b border-slate-200 p-5 lg:border-b-0 lg:border-r sm:p-6">
        <div class="mb-4 flex items-center justify-between gap-3">
          <p class="text-xs font-semibold tracking-wide text-slate-500">知识库目录</p>
          <button type="button" class="plain-button text-xs" @click="loadTree">刷新目录</button>
        </div>
        <div v-if="loading" class="flex h-48 items-center justify-center text-sm text-slate-400">
          正在加载目录...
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
        <p class="text-xs font-semibold tracking-wide text-slate-500">导出选项</p>
        <div class="mt-4 rounded-xl border border-slate-200 bg-white p-4">
          <div class="flex items-start gap-3">
            <input
              id="include-children"
              v-model="includeChildren"
              type="checkbox"
              class="mt-0.5 h-4 w-4 rounded border-slate-300"
            />
            <label for="include-children" class="cursor-pointer text-sm text-slate-700">
              <span class="font-medium">包含子知识库</span>
              <span class="mt-1 block text-xs leading-5 text-slate-400">
                导出所选知识库下的全部层级内容
              </span>
            </label>
          </div>
        </div>
        <div class="mt-4 flex items-center justify-between text-sm">
          <span class="text-slate-500">已选择</span>
          <span class="font-semibold text-slate-800">{{ selectedCount }} 个知识库</span>
        </div>
        <p v-if="selectedCount" class="mt-2 line-clamp-2 text-xs leading-5 text-slate-500">
          {{ selectedNames.join('、') }}
        </p>
        <button
          type="button"
          class="primary-button mt-5 w-full"
          :disabled="selectedCount === 0 || exporting"
          @click="handleExport"
        >
          {{ exporting ? '导出中...' : `导出 ${selectedCount} 个知识库` }}
        </button>
        <button
          v-if="selectedCount"
          type="button"
          class="plain-button mt-2 w-full text-xs"
          @click="clearSelection"
        >
          清空选择
        </button>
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
