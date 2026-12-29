<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import { confirmDialog, toast } from '../feedback'
import { ensureSliceTypes, sliceTypes, sliceTypesError, sliceTypesLoading } from '../store'
import { Check, LoaderCircle, RefreshCw, TriangleAlert } from '@lucide/vue'
import ChoiceGroup from './ChoiceGroup.vue'
import IconButton from './IconButton.vue'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  file: { type: Object, default: null },
})

const emit = defineEmits(['close', 'updated'])

const selectedSliceType = ref('smart')
const updating = ref(false)

watch(
  () => props.file,
  (file) => {
    if (!file) return
    selectedSliceType.value = file.slice_type || 'smart'
    ensureSliceTypes().catch(() => {})
  },
  { immediate: true },
)

const handleUpdate = async () => {
  if (!props.file || updating.value) return
  const currentSliceType = props.file.slice_type || 'smart'
  if (selectedSliceType.value === currentSliceType) {
    const confirmed = await confirmDialog({
      title: '重新解析文件',
      message: '切片方式未变化，是否重新解析该文件？',
      confirmText: '重新解析',
    })
    if (!confirmed) return
  }

  updating.value = true
  try {
    await api.updateFile(props.file.id, { slice_type: selectedSliceType.value })
    toast.success('已更新切片方式并提交重新解析')
    emit('updated')
    emit('close')
  } catch (e) {
    toast.error('更新失败：' + e.message)
  } finally {
    updating.value = false
  }
}
</script>

<template>
  <BaseModal
    :show="Boolean(file)"
    title="修改切片方式"
    :subtitle="file?.filename || ''"
    size="sm"
    :close-disabled="updating"
    @close="emit('close')"
  >
    <div class="p-6 space-y-5">
      <div v-if="sliceTypesLoading" role="status" aria-label="加载切片方式"><LoaderCircle class="animate-spin" aria-hidden="true" /></div>
      <div v-else-if="sliceTypesError" class="inline-error">
        {{ sliceTypesError }}
        <IconButton :icon="RefreshCw" class="compact" label="重试" @click="ensureSliceTypes(true)" />
      </div>
      <ChoiceGroup v-else v-model="selectedSliceType" label="切片方式" :options="sliceTypes" class="[&_legend]:sr-only" />
      <p class="flex items-center gap-2 text-xs text-amber-800 bg-amber-50 rounded-xl p-3">
        <TriangleAlert :size="16" aria-hidden="true" />
        将删除现有切片并重新解析
      </p>
    </div>

    <template #footer>
      <div class="dialog-actions">
        <IconButton
          :icon="Check"
          class="primary-button"
          label="确认修改并重新解析"
          :busy="updating"
          :disabled="updating"
          @click="handleUpdate"
        />
      </div>
    </template>
  </BaseModal>
</template>
