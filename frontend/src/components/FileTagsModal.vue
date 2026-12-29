<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import { toast } from '../feedback'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  file: { type: Object, default: null },
})

const emit = defineEmits(['close', 'updated'])

const editingTags = ref([])
const newTag = ref('')
const saving = ref(false)

const parseTags = (raw) => {
  if (!raw) return []
  if (Array.isArray(raw)) return [...raw]
  try {
    const parsed = JSON.parse(raw)
    return Array.isArray(parsed) ? parsed : []
  } catch {
    return []
  }
}

watch(
  () => props.file,
  (file) => {
    editingTags.value = file ? parseTags(file.tags) : []
    newTag.value = ''
  },
  { immediate: true },
)

const addTag = () => {
  const tag = newTag.value.trim()
  if (!tag) return
  if (editingTags.value.includes(tag)) {
    toast.info('该标签已存在')
    return
  }
  editingTags.value.push(tag)
  newTag.value = ''
}

const removeTag = (index) => {
  editingTags.value.splice(index, 1)
}

const handleSave = async () => {
  if (!props.file || saving.value) return
  saving.value = true
  try {
    await api.updateFile(props.file.id, { tags: editingTags.value })
    toast.success('标签已保存')
    emit('updated')
    emit('close')
  } catch (e) {
    toast.error('更新标签失败：' + e.message)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <BaseModal
    :show="Boolean(file)"
    title="管理标签"
    :subtitle="file?.filename || ''"
    size="sm"
    :close-disabled="saving"
    @close="emit('close')"
  >
    <div class="p-6 space-y-5">
      <div class="flex gap-2">
        <input
          v-model="newTag"
          type="text"
          placeholder="输入标签名称..."
          class="flex-1 px-3 py-2 border border-slate-200 rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
          @keyup.enter="addTag"
        />
        <button type="button" class="primary-button" @click="addTag">添加</button>
      </div>

      <div>
        <p class="text-xs font-medium text-slate-500 mb-2">当前标签</p>
        <div
          v-if="editingTags.length === 0"
          class="rounded-xl border border-dashed border-slate-200 py-8 text-center text-sm text-slate-400"
        >
          暂无标签
        </div>
        <div v-else class="flex flex-wrap gap-2">
          <div
            v-for="(tag, index) in editingTags"
            :key="`${tag}-${index}`"
            class="flex items-center gap-1 px-3 py-1.5 bg-blue-50 text-blue-700 rounded-lg border border-blue-100"
          >
            <span class="text-sm">{{ tag }}</span>
            <button
              type="button"
              class="ml-1 p-0.5 text-blue-400 hover:text-red-600 hover:bg-red-50 rounded transition-colors"
              :aria-label="`移除标签 ${tag}`"
              @click="removeTag(index)"
            >
              ✕
            </button>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <div class="dialog-actions">
        <button type="button" class="secondary-button" :disabled="saving" @click="emit('close')">
          取消
        </button>
        <button type="button" class="primary-button" :disabled="saving" @click="handleSave">
          {{ saving ? '保存中...' : '保存' }}
        </button>
      </div>
    </template>
  </BaseModal>
</template>
