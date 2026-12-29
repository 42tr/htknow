<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import { toast } from '../feedback'
import { parseFileTags } from '../fileTags'
import { Check } from '@lucide/vue'
import TagEditor from './TagEditor.vue'
import IconButton from './IconButton.vue'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  file: { type: Object, default: null },
})

const emit = defineEmits(['close', 'updated'])

const editingTags = ref([])
const saving = ref(false)

watch(
  () => props.file,
  (file) => {
    editingTags.value = parseFileTags(file?.tags)
  },
  { immediate: true },
)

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
    <TagEditor v-if="file" :key="file.id" v-model="editingTags" class="p-6" />

    <template #footer>
      <div class="dialog-actions">
        <IconButton :icon="Check" label="保存标签" class="primary-button" :busy="saving" :disabled="saving" @click="handleSave" />
      </div>
    </template>
  </BaseModal>
</template>
