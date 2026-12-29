<script setup>
import { ChevronDown, ChevronUp, Download, Trash2 } from '@lucide/vue'
import IconButton from './IconButton.vue'
import { ref } from 'vue'
import { api } from '../api.js'
import { confirmDialog, toast } from '../feedback'

defineProps({
  records: {
    type: Array,
    default: () => [],
  },
})

const emit = defineEmits(['clear'])
const expanded = ref(false)

const formatTime = (iso) => {
  const d = new Date(iso)
  return d.toLocaleString('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  })
}

const formatKbNames = (names) => {
  if (!names || names.length === 0) return '-'
  if (names.length <= 2) return names.join('、')
  return `${names[0]}、${names[1]} 等 ${names.length} 个`
}

const formatSize = (num) => {
  if (num >= 10000) return `${(num / 10000).toFixed(1)}万`
  return String(num)
}

const handleClear = async () => {
  const confirmed = await confirmDialog({
    title: '清空导出记录',
    message: '确定要清空所有本地导出记录吗？已导出的文件不受影响。',
    confirmText: '清空',
    danger: true,
  })
  if (!confirmed) return
  emit('clear')
}

const downloadExport = async (record) => {
  if (!record.exportId) return
  try {
    await api.downloadExport(record.exportId, `${record.exportId}.zip`)
  } catch (error) {
    toast.error(error?.message || '下载失败')
  }
}
</script>

<template>
  <div class="mt-8 border border-slate-200 rounded-xl bg-white overflow-hidden">
    <div class="w-full px-5 py-3 flex items-center justify-between hover:bg-slate-50 transition-colors">
      <button
        type="button"
        class="flex flex-1 items-center gap-2 text-left"
        :aria-expanded="expanded"
        @click="expanded = !expanded"
      >
        <component :is="expanded ? ChevronUp : ChevronDown" :size="16" aria-hidden="true" />
        <span class="font-medium text-slate-700">导出记录</span>
        <span class="text-xs text-slate-400 bg-slate-100 px-2 py-0.5 rounded-full">{{ records.length }}</span>
      </button>
      <IconButton v-if="records.length" :icon="Trash2" class="compact danger" label="清空导出记录" @click="handleClear" />
    </div>

    <div v-if="expanded" class="border-t border-slate-100">
      <div v-if="records.length === 0" class="px-5 py-8 text-center text-slate-400 text-sm">
        暂无导出记录
      </div>
      <div v-else class="divide-y divide-slate-100 max-h-96 overflow-y-auto">
        <div
          v-for="record in records"
          :key="record.id"
          class="px-5 py-3 hover:bg-slate-50 transition-colors"
        >
          <div class="flex items-start justify-between gap-3">
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-2 mb-1">
                <span class="text-xs text-slate-400">{{ formatTime(record.timestamp) }}</span>
                <span class="text-xs px-1.5 py-0.5 rounded bg-blue-50 text-blue-600 border border-blue-100">
                  {{ record.kbCount || record.kb_ids?.length || 0 }} 个知识库
                </span>
              </div>
              <div class="text-sm text-slate-700 truncate" :title="record.kbNames?.join('、')">
                {{ formatKbNames(record.kbNames) }}
              </div>
              <div class="flex items-center gap-3 mt-1.5 text-xs text-slate-400">
                <span v-if="record.fileCount">{{ formatSize(record.fileCount) }} 文件</span>
                <span v-if="record.sliceCount">{{ formatSize(record.sliceCount) }} 切片</span>
                <span v-if="record.tantivyDocCount">{{ formatSize(record.tantivyDocCount) }} 索引</span>
              </div>
            </div>
            <IconButton :icon="Download" label="下载导出文件" @click="downloadExport(record)" />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
