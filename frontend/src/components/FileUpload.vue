<script setup>
import { ref, computed, onMounted } from 'vue'
import { api } from '../api'
import {
  currentKb,
  ensureSliceTypes,
  sliceTypes,
  sliceTypesError,
  sliceTypesLoading,
} from '../store'
import KnowledgeBaseSelector from './KnowledgeBaseSelector.vue'
import ResourceIcon from './ResourceIcon.vue'

const emit = defineEmits(['uploaded', 'done', 'busy'])

const selectedKb = ref(
  currentKb.value.id
    ? { ...currentKb.value }
    : { id: null, name: '不分配到知识库', kb_type: 'analysis' },
)
const showKbSelector = ref(false)

const files = ref([])
const uploading = ref(false)
const uploadStatus = ref('')
const uploadError = ref('')
const isDragging = ref(false)
const tags = ref([])
const newTag = ref('')
const isPublic = ref(false)
const sliceType = ref('smart')
const isStorageKb = computed(() => selectedKb.value?.kb_type === 'storage')

onMounted(() => {
  ensureSliceTypes().catch(() => {})
})

const handleKbSelect = (kb) => {
  if (kb) {
    selectedKb.value = kb
  } else {
    selectedKb.value = {
      id: null,
      name: '不分配到知识库',
      kb_type: 'analysis',
    }
  }
}

const handleFileSelect = (e) => {
  const selectedFiles = Array.from(e.target.files || [])
  files.value = [...files.value, ...selectedFiles]
}

const handleDrop = (e) => {
  isDragging.value = false
  const droppedFiles = Array.from(e.dataTransfer.files || [])
  files.value = [...files.value, ...droppedFiles]
}

const removeFile = (index) => {
  files.value.splice(index, 1)
}

const formatFileSize = (bytes) => {
  if (bytes === 0) return '0 B'
  const k = 1024
  const sizes = ['B', 'KB', 'MB', 'GB']
  const i = Math.floor(Math.log(bytes) / Math.log(k))
  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i]
}

const addTag = () => {
  const tag = newTag.value.trim()
  if (tag && !tags.value.includes(tag)) {
    tags.value.push(tag)
    newTag.value = ''
  }
}

const removeTag = (index) => {
  tags.value.splice(index, 1)
}

const handleUpload = async () => {
  if (files.value.length === 0) return

  uploading.value = true
  emit('busy', true)
  uploadStatus.value = ''
  uploadError.value = ''

  try {
    await api.uploadFiles(
      selectedKb.value?.id,
      files.value,
      tags.value,
      isPublic.value,
      sliceType.value,
    )
    uploadStatus.value = `成功上传 ${files.value.length} 个文件到「${selectedKb.value.name}」`
    emit('uploaded')
    files.value = []
    tags.value = []
    isPublic.value = false
    sliceType.value = 'smart'
  } catch (e) {
    uploadError.value = e.message
  } finally {
    uploading.value = false
    emit('busy', false)
  }
}
</script>

<template>
  <div class="upload-form max-w-2xl mx-auto p-6">
    <!-- Knowledge Base Select -->
    <div class="bg-white rounded-xl p-5 border border-slate-200 mb-4">
      <label class="block text-sm font-medium text-slate-700 mb-2">
        上传到知识库（可选）
      </label>
      <button
        type="button"
        class="w-full px-4 py-3 bg-slate-50 border border-slate-200 rounded-xl focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-transparent text-left"
        @click="showKbSelector = true"
      >
        <span class="font-medium text-blue-600">{{ selectedKb.name }}</span>
      </button>
      <p class="mt-2 text-xs text-slate-500">
        点击选择文件要上传到的知识库层级
      </p>
    </div>

    <KnowledgeBaseSelector
      :show="showKbSelector"
      @close="showKbSelector = false"
      @select="handleKbSelect"
    />

    <details class="upload-options">
      <summary>标签、可见性与解析选项</summary>
      <!-- Tags Input -->
      <div class="bg-white rounded-xl p-5 border border-slate-200 mb-4">
        <label class="block text-sm font-medium text-slate-700 mb-2">
          文件标签（可选）
        </label>
        <div class="flex gap-2 mb-3">
          <input
            v-model="newTag"
            type="text"
            placeholder="输入标签名称..."
            class="flex-1 px-3 py-2 border border-slate-200 rounded-lg focus:outline-none focus:ring-2 focus:ring-blue-500 text-sm"
            @keyup.enter="addTag"
          />
          <button type="button" class="primary-button button-sm" @click="addTag">
            添加
          </button>
        </div>
        <div v-if="tags.length > 0" class="flex flex-wrap gap-2">
          <div
            v-for="(tag, index) in tags"
            :key="index"
            class="flex items-center gap-1 px-3 py-1.5 bg-blue-50 text-blue-600 rounded-lg border border-blue-100 text-sm"
          >
            <span>{{ tag }}</span>
            <button
              type="button"
              class="ml-1 p-0.5 text-blue-400 hover:text-red-500 hover:bg-red-50 rounded transition-all"
              :aria-label="`移除标签 ${tag}`"
              @click="removeTag(index)"
            >
              ✕
            </button>
          </div>
        </div>
        <p class="mt-2 text-xs text-slate-500">
          为上传的文件添加标签，方便分类和搜索
        </p>
      </div>

      <!-- Public/Private Toggle -->
      <div class="bg-white rounded-xl p-5 border border-slate-200 mb-4">
        <label class="block text-sm font-medium text-slate-700 mb-3">
          文件可见性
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
              <p class="text-xs text-slate-500 mt-0.5">仅自己可见</p>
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
              <p class="text-xs text-slate-500 mt-0.5">所有人可见</p>
            </div>
          </label>
        </div>
      </div>

      <!-- Slice Type Selection -->
      <div v-if="isStorageKb" class="bg-white rounded-xl p-5 border border-slate-200 mb-4">
        <label class="block text-sm font-medium text-slate-700 mb-3">切片方式</label>
        <div class="p-4 rounded-xl border border-amber-200 bg-amber-50 text-amber-800 text-sm">
          <p class="font-medium">存储型知识库不进行解析</p>
          <p class="text-xs text-amber-700 mt-1">
            文件将直接保存，不会生成切片、Wiki 或知识图谱
          </p>
        </div>
      </div>
      <div v-else class="bg-white rounded-xl p-5 border border-slate-200 mb-4">
        <label class="block text-sm font-medium text-slate-700 mb-3">切片方式</label>
        <p v-if="sliceTypesLoading" class="text-sm text-slate-500">加载切片方式...</p>
        <p v-else-if="sliceTypesError" class="text-sm text-red-500">{{ sliceTypesError }}</p>
        <div v-else class="space-y-2.5">
          <label
            v-for="type in sliceTypes"
            :key="type.value"
            :class="[
              'flex items-start gap-3 p-3.5 rounded-xl border-2 cursor-pointer transition-all',
              sliceType === type.value
                ? 'border-blue-500 bg-blue-50'
                : 'border-slate-200 hover:border-slate-300',
            ]"
          >
            <input v-model="sliceType" type="radio" :value="type.value" class="mt-1 w-4 h-4" />
            <div class="flex-1">
              <div class="font-medium text-sm text-slate-800">{{ type.label }}</div>
              <p class="text-xs text-slate-500 leading-relaxed mt-0.5">
                {{ type.description }}
              </p>
            </div>
          </label>
        </div>
      </div>
    </details>

    <!-- Drop Zone -->
    <div
      :class="[
        'drop-zone rounded-xl border-2 border-dashed p-8 text-center transition-all duration-200',
        isDragging
          ? 'border-blue-500 bg-blue-50'
          : 'border-slate-200 hover:border-slate-300',
      ]"
      @dragover.prevent="isDragging = true"
      @dragleave.prevent="isDragging = false"
      @drop.prevent="handleDrop"
    >
      <div class="upload-symbol w-14 h-14 bg-slate-100 rounded-full flex items-center justify-center mx-auto mb-4">
        <svg class="w-7 h-7 text-slate-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 16a4 4 0 01-.88-7.903A5 5 0 1115.9 6L16 6a5 5 0 011 9.9M15 13l-3-3m0 0l-3 3m3-3v12" />
        </svg>
      </div>
      <p class="text-slate-600 mb-2 text-sm">拖拽文件到这里，或</p>
      <label class="primary-button cursor-pointer">
        选择文件
        <input type="file" multiple class="hidden" @change="handleFileSelect" />
      </label>
      <p class="mt-3 text-xs text-slate-400">
        支持 PDF、Word、Excel、PPT、TXT、Markdown、图片与音频等格式
      </p>
    </div>

    <!-- File List -->
    <div
      v-if="files.length > 0"
      class="mt-4 bg-white rounded-xl border border-slate-200 overflow-hidden"
    >
      <div class="p-4 border-b border-slate-100 flex items-center justify-between">
        <span class="text-sm font-medium text-slate-700">待上传文件 ({{ files.length }})</span>
        <button type="button" class="text-xs text-slate-500 hover:text-red-500" @click="files = []">
          清空
        </button>
      </div>
      <ul class="divide-y divide-slate-100">
        <li
          v-for="(file, index) in files"
          :key="index"
          class="px-4 py-3 flex items-center justify-between hover:bg-slate-50"
        >
          <div class="flex items-center gap-3 min-w-0">
            <div class="w-8 h-8 bg-slate-100 text-slate-500 rounded-lg flex items-center justify-center shrink-0">
              <ResourceIcon type="file" class="w-4 h-4" />
            </div>
            <div class="min-w-0">
              <p class="text-sm text-slate-700 truncate">{{ file.name }}</p>
              <p class="text-xs text-slate-400">{{ formatFileSize(file.size) }}</p>
            </div>
          </div>
          <button
            type="button"
            class="p-1.5 text-slate-400 hover:text-red-500 hover:bg-red-50 rounded-lg transition-all"
            :aria-label="`移除 ${file.name}`"
            @click="removeFile(index)"
          >
            ✕
          </button>
        </li>
      </ul>
    </div>

    <!-- Upload Button -->
    <button
      type="button"
      class="primary-button button-lg w-full mt-4"
      :disabled="files.length === 0 || uploading"
      @click="handleUpload"
    >
      <span v-if="uploading" class="flex items-center justify-center gap-2">
        <svg class="animate-spin h-4 w-4" fill="none" viewBox="0 0 24 24">
          <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4" />
          <path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z" />
        </svg>
        上传中...
      </span>
      <span v-else>上传文件</span>
    </button>

    <!-- Status Messages -->
    <p v-if="uploadStatus" class="mt-4 text-center text-emerald-700 text-sm">
      {{ uploadStatus }}
    </p>
    <p v-if="uploadError" role="alert" class="inline-error mt-4 text-center">
      {{ uploadError }}
    </p>

    <div v-if="uploadStatus" class="upload-next mt-4">
      <p class="text-sm text-emerald-800">
        {{
          isStorageKb
            ? '文件已保存。'
            : '文件已上传，可在知识库顶部的文件状态条查看处理状态。'
        }}
      </p>
      <button type="button" class="primary-button" @click="emit('done')">完成</button>
    </div>
  </div>
</template>
