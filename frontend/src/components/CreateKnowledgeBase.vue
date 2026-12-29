<script setup>
import { ref } from 'vue'
import { api } from '../api'
import { toast } from '../feedback'
import { Check, FolderPlus } from '@lucide/vue'
import IconButton from './IconButton.vue'
import ChoiceGroup from './ChoiceGroup.vue'
import VisibilityPicker from './VisibilityPicker.vue'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  parentId: {
    type: Number,
    default: null,
  },
  hideTrigger: {
    type: Boolean,
    default: false,
  },
})

const emit = defineEmits(['created'])

const showModal = ref(false)
const name = ref('')
const description = ref('')
const kbType = ref('analysis')
const isPublic = ref(false)
const creating = ref(false)
const error = ref('')

const resetForm = () => {
  name.value = ''
  description.value = ''
  kbType.value = 'analysis'
  isPublic.value = false
  error.value = ''
}

const closeModal = () => {
  if (creating.value) return
  showModal.value = false
  resetForm()
}

const handleCreate = async () => {
  if (!name.value.trim()) {
    error.value = '请输入知识库名称'
    return
  }

  creating.value = true
  error.value = ''

  try {
    const createdName = name.value.trim()
    await api.createKnowledgeBase({
      name: createdName,
      description: description.value.trim(),
      kb_type: kbType.value,
      parent_id: props.parentId,
      is_public: isPublic.value,
    })
    showModal.value = false
    resetForm()
    toast.success(`已创建知识库「${createdName}」`)
    emit('created')
  } catch (e) {
    error.value = e.message
  } finally {
    creating.value = false
  }
}

defineExpose({
  open: () => {
    resetForm()
    showModal.value = true
  },
})
</script>

<template>
  <div>
    <IconButton
      v-if="!hideTrigger"
      :icon="FolderPlus"
      class="primary-button"
      label="新建知识库"
      @click="showModal = true"
    />

    <BaseModal
      :show="showModal"
      :title="parentId ? '新建子知识库' : '新建知识库'"
      size="md"
      :close-disabled="creating"
      @close="closeModal"
    >
      <form id="create-kb-form" class="p-6 space-y-4" @submit.prevent="handleCreate">
        <div>
          <label for="kb-name" class="block text-sm font-medium text-slate-700 mb-1.5">
            名称 <span class="text-red-500">*</span>
          </label>
          <input
            v-model="name"
            type="text"
            id="kb-name"
            class="w-full px-3.5 py-2.5 bg-slate-50 border border-slate-200 rounded-xl text-sm focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-transparent"
            required
          />
        </div>

        <div>
          <label for="kb-description" class="block text-sm font-medium text-slate-700 mb-1.5">
            描述
          </label>
          <textarea
            v-model="description"
            id="kb-description"
            rows="2"
            class="w-full px-3.5 py-2.5 bg-slate-50 border border-slate-200 rounded-xl text-sm focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-transparent resize-none"
          ></textarea>
        </div>

        <VisibilityPicker v-model="isPublic" />
        <ChoiceGroup
          v-model="kbType"
          label="类型"
          :options="[
            { value: 'analysis', label: '解析', description: '解析并切片，支持检索、Wiki 和图谱' },
            { value: 'storage', label: '仅存储' },
          ]"
        />
        <p v-if="error" role="alert" class="inline-error">{{ error }}</p>
      </form>

      <template #footer>
        <div class="dialog-actions">
          <IconButton type="submit" form="create-kb-form" class="primary-button" :icon="Check" label="创建知识库" :busy="creating" :disabled="creating" />
        </div>
      </template>
    </BaseModal>
  </div>
</template>
