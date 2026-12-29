<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import { confirmDialog, toast } from '../feedback'
import { ensureSliceTypes, sliceTypes, sliceTypesError, sliceTypesLoading } from '../store'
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
      <div v-if="sliceTypesLoading" class="text-sm text-slate-500">加载切片方式...</div>
      <div v-else-if="sliceTypesError" class="inline-error">
        {{ sliceTypesError }}
        <button type="button" class="underline ml-2" @click="ensureSliceTypes(true)">重试</button>
      </div>
      <div v-else class="space-y-2">
        <label
          v-for="type in sliceTypes"
          :key="type.value"
          :class="[
            'flex items-start gap-3 p-3 rounded-xl border-2 cursor-pointer transition-all',
            selectedSliceType === type.value
              ? 'border-blue-500 bg-blue-50'
              : 'border-slate-200 hover:border-slate-300',
          ]"
        >
          <input
            v-model="selectedSliceType"
            type="radio"
            :value="type.value"
            class="mt-1 w-4 h-4"
          />
          <div>
            <p class="font-medium text-sm text-slate-800">{{ type.label }}</p>
            <p class="text-xs text-slate-500 mt-0.5">{{ type.description }}</p>
          </div>
        </label>
      </div>

      <div class="bg-amber-50 border border-amber-200 rounded-xl p-3">
        <p class="text-xs text-amber-800 leading-relaxed">
          <span class="font-semibold">注意：</span>修改切片方式将删除现有切片并重新处理文件。
        </p>
      </div>
    </div>

    <template #footer>
      <div class="dialog-actions">
        <button type="button" class="secondary-button" :disabled="updating" @click="emit('close')">
          取消
        </button>
        <button type="button" class="primary-button" :disabled="updating" @click="handleUpdate">
          {{ updating ? '更新中...' : '确认修改' }}
        </button>
      </div>
    </template>
  </BaseModal>
</template>
