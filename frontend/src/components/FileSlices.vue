<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../api'
import { confirmDialog, toast } from '../feedback'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  file: {
    type: Object,
    required: true,
  },
})

const emit = defineEmits(['close'])

const slices = ref([])
const loading = ref(true)
const error = ref('')
const expandedSlice = ref(null)

const editingSliceId = ref(null)
const editingContent = ref('')
const saving = ref(false)

const loadSlices = async () => {
  loading.value = true
  error.value = ''
  try {
    slices.value = await api.getFileSlices(props.file.id)
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}

const toggleExpand = (id) => {
  if (editingSliceId.value !== null) return
  expandedSlice.value = expandedSlice.value === id ? null : id
}

const isOfficeFile = (filename) => {
  if (!filename) return false
  return /\.(pdf|doc|docx|ppt|pptx|xlsx|xls)$/i.test(filename)
}

const isExcelFile = (filename) => {
  if (!filename) return false
  return /\.(xlsx|xls)$/i.test(filename)
}

const canHighlight = () => isOfficeFile(props.file?.filename)

const openViewer = (slice) => {
  if (!canHighlight() || editingSliceId.value !== null) return

  const params = new URLSearchParams({
    file_id: String(props.file.id),
    slice_id: String(slice.id),
  })
  const viewer = isExcelFile(props.file?.filename)
    ? 'excel-viewer.html'
    : 'pdf-highlight.html'
  window.open(`/${viewer}?${params.toString()}`, '_blank', 'noopener')
}

const truncateText = (text, maxLength = 200) => {
  if (!text || text.length <= maxLength) return text
  return text.substring(0, maxLength) + '...'
}

const startEdit = async (slice) => {
  if (editingSliceId.value !== null && editingSliceId.value !== slice.id) {
    const confirmed = await confirmDialog({
      title: '放弃未保存的修改',
      message: '当前有正在编辑的切片尚未保存，切换后修改会丢失。是否继续？',
      confirmText: '放弃并切换',
      danger: true,
    })
    if (!confirmed) return
  }
  editingSliceId.value = slice.id
  editingContent.value = slice.content
  expandedSlice.value = slice.id
}

const cancelEdit = () => {
  editingSliceId.value = null
  editingContent.value = ''
}

const saveEdit = async (slice) => {
  const content = editingContent.value.trim()
  if (!content) {
    toast.warning('切片内容不能为空')
    return
  }

  saving.value = true
  try {
    const updatedSlices = await api.updateSlices(props.file.id, [
      { id: slice.id, content, expected_content: slice.content },
    ])
    const updated = updatedSlices.find((s) => s.id === slice.id)
    if (updated) {
      const idx = slices.value.findIndex((s) => s.id === slice.id)
      if (idx !== -1) slices.value[idx] = updated
    }
    editingSliceId.value = null
    editingContent.value = ''
    toast.success('切片已保存')
  } catch (e) {
    toast.error('保存失败：' + e.message)
  } finally {
    saving.value = false
  }
}

onMounted(loadSlices)
</script>

<template>
  <BaseModal
    title="文件切片"
    :subtitle="file.filename"
    size="lg"
    :close-disabled="saving"
    @close="emit('close')"
  >
    <div class="p-6">
      <div v-if="loading" class="flex justify-center py-12">
        <div class="flex items-center gap-3 text-slate-500">
          <svg class="animate-spin h-5 w-5" fill="none" viewBox="0 0 24 24">
            <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4" />
            <path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z" />
          </svg>
          <span>加载切片...</span>
        </div>
      </div>

      <div v-else-if="error" class="text-center py-12">
        <p class="text-red-500 mb-4">{{ error }}</p>
        <button type="button" class="secondary-button" @click="loadSlices">重试</button>
      </div>

      <div v-else-if="slices.length === 0" class="empty-state">
        暂无切片数据
      </div>

      <div v-else class="space-y-3">
        <p class="text-sm text-slate-500 mb-4">共 {{ slices.length }} 个切片</p>

        <div
          v-for="(slice, index) in slices"
          :key="slice.id"
          class="bg-slate-50 rounded-xl border border-slate-200 overflow-hidden"
        >
          <div class="p-4 hover:bg-slate-100/70 transition-colors">
            <div class="flex items-start gap-3">
              <span class="shrink-0 w-8 h-8 bg-white border border-slate-200 rounded-lg flex items-center justify-center text-sm font-medium text-slate-600">
                {{ index + 1 }}
              </span>
              <div class="flex-1 min-w-0">
                <div v-if="editingSliceId !== slice.id">
                  <p
                    class="text-sm text-slate-700 whitespace-pre-wrap wrap-break-words cursor-pointer"
                    @click="toggleExpand(slice.id)"
                  >
                    {{ expandedSlice === slice.id ? slice.content : truncateText(slice.content) }}
                  </p>
                  <button
                    v-if="slice.content && slice.content.length > 200"
                    type="button"
                    class="mt-2 text-xs text-blue-600 hover:underline"
                    @click="toggleExpand(slice.id)"
                  >
                    {{ expandedSlice === slice.id ? '收起内容' : '展开全部' }}
                  </button>
                </div>

                <div v-else class="space-y-3">
                  <textarea
                    v-model="editingContent"
                    rows="6"
                    class="w-full p-3 text-sm text-slate-700 bg-white border border-slate-300 rounded-lg focus:outline-none focus:ring-2 focus:ring-blue-500 resize-y"
                    :disabled="saving"
                    placeholder="请输入切片内容"
                  ></textarea>
                  <div class="dialog-actions">
                    <button type="button" class="secondary-button" :disabled="saving" @click="cancelEdit">
                      取消
                    </button>
                    <button type="button" class="primary-button" :disabled="saving" @click="saveEdit(slice)">
                      {{ saving ? '保存中...' : '保存' }}
                    </button>
                  </div>
                </div>

                <div class="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    v-if="editingSliceId !== slice.id"
                    type="button"
                    class="inline-flex items-center gap-1 text-xs font-medium text-blue-700 bg-blue-50 px-2.5 py-1 rounded-full hover:bg-blue-100"
                    @click="startEdit(slice)"
                  >
                    <span>编辑</span>
                  </button>
                  <button
                    v-if="canHighlight() && editingSliceId !== slice.id"
                    type="button"
                    class="inline-flex items-center gap-1 text-xs font-medium text-amber-700 bg-amber-50 px-2.5 py-1 rounded-full hover:bg-amber-100"
                    @click="openViewer(slice)"
                  >
                    <span>定位原文 ↗</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <div class="dialog-actions">
        <button type="button" class="secondary-button" :disabled="saving" @click="emit('close')">
          关闭
        </button>
      </div>
    </template>
  </BaseModal>
</template>
