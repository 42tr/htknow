<script setup>
import { ref } from 'vue'
import { api } from '../api'
import { toast } from '../feedback'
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
    <button
      v-if="!hideTrigger"
      type="button"
      class="primary-button"
      @click="showModal = true"
    >
      ＋ 新建知识库
    </button>

    <BaseModal
      :show="showModal"
      title="新建知识库"
      :subtitle="parentId ? '在当前知识库下创建子知识库' : '创建一个新的顶层知识库'"
      size="md"
      :close-disabled="creating"
      @close="closeModal"
    >
      <form id="create-kb-form" class="p-6 space-y-4" @submit.prevent="handleCreate">
        <div>
          <label class="block text-sm font-medium text-slate-700 mb-1.5">
            名称 <span class="text-red-500">*</span>
          </label>
          <input
            v-model="name"
            type="text"
            placeholder="输入知识库名称"
            class="w-full px-3.5 py-2.5 bg-slate-50 border border-slate-200 rounded-xl text-sm focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-transparent"
            required
          />
        </div>

        <div>
          <label class="block text-sm font-medium text-slate-700 mb-1.5">
            描述
          </label>
          <textarea
            v-model="description"
            placeholder="输入知识库描述（可选）"
            rows="3"
            class="w-full px-3.5 py-2.5 bg-slate-50 border border-slate-200 rounded-xl text-sm focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-transparent resize-none"
          ></textarea>
        </div>

        <div>
          <label class="block text-sm font-medium text-slate-700 mb-2">
            可见性
          </label>
          <div class="grid grid-cols-2 gap-3">
            <label
              :class="[
                'flex items-start gap-3 p-3.5 rounded-xl border-2 cursor-pointer transition-all',
                !isPublic
                  ? 'border-blue-500 bg-blue-50'
                  : 'border-slate-200 hover:border-slate-300',
              ]"
            >
              <input v-model="isPublic" type="radio" :value="false" class="mt-0.5 w-4 h-4" />
              <div>
                <div class="font-medium text-sm text-slate-800">私有</div>
                <p class="text-xs text-slate-500 mt-0.5">仅自己和授权成员可见</p>
              </div>
            </label>
            <label
              :class="[
                'flex items-start gap-3 p-3.5 rounded-xl border-2 cursor-pointer transition-all',
                isPublic
                  ? 'border-emerald-500 bg-emerald-50'
                  : 'border-slate-200 hover:border-slate-300',
              ]"
            >
              <input v-model="isPublic" type="radio" :value="true" class="mt-0.5 w-4 h-4" />
              <div>
                <div class="font-medium text-sm text-slate-800">公开</div>
                <p class="text-xs text-slate-500 mt-0.5">所有人可见与检索</p>
              </div>
            </label>
          </div>
        </div>

        <div>
          <label class="block text-sm font-medium text-slate-700 mb-2">
            类型
          </label>
          <div class="grid grid-cols-2 gap-3">
            <label
              :class="[
                'flex items-start gap-3 p-3.5 rounded-xl border-2 cursor-pointer transition-all',
                kbType === 'analysis'
                  ? 'border-blue-500 bg-blue-50'
                  : 'border-slate-200 hover:border-slate-300',
              ]"
            >
              <input v-model="kbType" type="radio" value="analysis" class="mt-0.5 w-4 h-4" />
              <div>
                <div class="font-medium text-sm text-slate-800">分析型</div>
                <p class="text-xs text-slate-500 mt-0.5">解析并切片，支持搜索、Wiki 与图谱</p>
              </div>
            </label>
            <label
              :class="[
                'flex items-start gap-3 p-3.5 rounded-xl border-2 cursor-pointer transition-all',
                kbType === 'storage'
                  ? 'border-amber-500 bg-amber-50'
                  : 'border-slate-200 hover:border-slate-300',
              ]"
            >
              <input v-model="kbType" type="radio" value="storage" class="mt-0.5 w-4 h-4" />
              <div>
                <div class="font-medium text-sm text-slate-800">存储型</div>
                <p class="text-xs text-slate-500 mt-0.5">仅存储文件，不进行解析</p>
              </div>
            </label>
          </div>
        </div>

        <p v-if="error" role="alert" class="inline-error">{{ error }}</p>
      </form>

      <template #footer>
        <div class="dialog-actions">
          <button type="button" class="secondary-button" :disabled="creating" @click="closeModal">
            取消
          </button>
          <button type="submit" form="create-kb-form" class="primary-button" :disabled="creating">
            {{ creating ? '创建中...' : '创建' }}
          </button>
        </div>
      </template>
    </BaseModal>
  </div>
</template>
