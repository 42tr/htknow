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
import { Check, ChevronDown, FilePlus2, Files, FileText, Folder, Globe, LoaderCircle, Lock, SlidersHorizontal, Trash2, Upload, X } from '@lucide/vue'
import ChoiceGroup from './ChoiceGroup.vue'
import IconButton from './IconButton.vue'
import IconLabel from './IconLabel.vue'
import TagEditor from './TagEditor.vue'
import VisibilityPicker from './VisibilityPicker.vue'

const emit = defineEmits(['uploaded', 'done', 'busy'])

const selectedKb = ref(
  currentKb.value.id
    ? { ...currentKb.value }
    : { id: null, name: '待归类文件', kb_type: 'analysis' },
)
const showKbSelector = ref(false)
const optionsOpen = ref(false)

const files = ref([])
const uploading = ref(false)
const uploadStatus = ref('')
const uploadError = ref('')
const isDragging = ref(false)
const tags = ref([])
const picker = ref(null)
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
      name: '待归类文件',
      kb_type: 'analysis',
    }
  }
}

const handleFileSelect = (e) => {
  const selectedFiles = Array.from(e.target.files || [])
  files.value = [...files.value, ...selectedFiles]
  if (selectedFiles.length) uploadStatus.value = ''
  e.target.value = ''
}

const handleDrop = (e) => {
  isDragging.value = false
  if (uploading.value) return
  const droppedFiles = Array.from(e.dataTransfer.files || [])
  files.value = [...files.value, ...droppedFiles]
  if (droppedFiles.length) uploadStatus.value = ''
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

const handleUpload = async () => {
  if (uploading.value || files.value.length === 0) return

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
    uploadStatus.value = `已上传 ${files.value.length} 个文件至「${selectedKb.value.name}」`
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
  <div class="upload-form p-6">
    <div class="flex items-center gap-2 mb-4">
      <button
        type="button"
        class="search-scope-chip flex-1 min-w-0 flex items-center gap-2 px-3 py-2.5 rounded-xl border border-slate-200 text-sm bg-slate-50"
        :aria-label="`上传到 ${selectedKb.name}，选择知识库`"
        :disabled="uploading"
        aria-haspopup="dialog"
        @click="showKbSelector = true"
      >
        <Folder :size="18" class="text-blue-600 shrink-0" aria-hidden="true" />
        <span class="truncate" :title="selectedKb.name">{{ selectedKb.name }}</span>
        <ChevronDown :size="16" class="ml-auto shrink-0" aria-hidden="true" />
      </button>
      <IconButton
        :icon="SlidersHorizontal"
        class="secondary-button"
        label="标签、可见性与切片方式"
        :aria-expanded="optionsOpen"
        @click="optionsOpen = !optionsOpen"
      />
    </div>

    <KnowledgeBaseSelector
      :show="showKbSelector"
      :selected-id="selectedKb.id"
      @close="showKbSelector = false"
      @select="handleKbSelect"
    />

    <fieldset v-show="optionsOpen" class="upload-options space-y-4" :disabled="uploading">
      <TagEditor v-model="tags" />
      <VisibilityPicker v-model="isPublic" />
      <p v-if="isStorageKb" class="text-sm text-slate-500">仅存储</p>
      <LoaderCircle v-else-if="sliceTypesLoading" class="animate-spin" aria-label="加载切片方式" />
      <p v-else-if="sliceTypesError" class="text-sm text-red-500" role="alert">{{ sliceTypesError }}</p>
      <ChoiceGroup v-else v-model="sliceType" label="切片方式" :options="sliceTypes" />
    </fieldset>

    <input ref="picker" type="file" multiple class="hidden" aria-label="选择文件" @change="handleFileSelect" />
    <button
      type="button"
      class="drop-zone w-full border-2 border-dashed p-8"
      aria-label="选择文件"
      title="点击选择或拖入文件"
      :class="{ 'bg-blue-50': isDragging }"
      :disabled="uploading"
      @click="picker?.click()"
      @dragover.prevent="isDragging = true"
      @dragleave.prevent="isDragging = false"
      @drop.prevent="handleDrop"
    >
      <span class="upload-symbol w-14 h-14 rounded-full flex items-center justify-center mx-auto pointer-events-none">
        <FilePlus2 :size="24" aria-hidden="true" />
      </span>
    </button>

    <div v-if="files.length" class="mt-4">
      <ul class="divide-y divide-slate-100 max-h-52 overflow-y-auto">
        <li v-for="(file, index) in files" :key="index" class="flex items-center gap-3 py-2">
          <FileText :size="17" class="shrink-0 text-slate-500" aria-hidden="true" />
          <span class="text-sm text-slate-700 truncate" :title="file.name">{{ file.name }}</span>
          <span class="ml-auto shrink-0 text-xs text-slate-500">{{ formatFileSize(file.size) }}</span>
          <IconButton :icon="X" :label="`移除 ${file.name}`" class="compact danger" :disabled="uploading" @click="removeFile(index)" />
        </li>
      </ul>
      <div class="flex items-center gap-2 mt-3">
        <IconLabel :icon="Files" label="文件数" class="text-sm text-slate-600">{{ files.length }}</IconLabel>
        <IconLabel v-if="!optionsOpen" :icon="isPublic ? Globe : Lock" :label="isPublic ? '公开' : '私有'" class="text-slate-500" />
        <IconButton :icon="Trash2" label="清空列表" class="danger ml-auto" :disabled="uploading" @click="files = []" />
        <IconButton :icon="Upload" label="上传文件" class="primary-button" :busy="uploading" :disabled="uploading" @click="handleUpload" />
      </div>
    </div>

    <p v-if="uploadError" role="alert" class="inline-error mt-4">{{ uploadError }}</p>
    <div v-if="uploadStatus" class="upload-next mt-4">
      <p role="status" class="text-sm text-emerald-800">{{ uploadStatus }}</p>
      <IconButton :icon="Check" label="完成" class="primary-button" @click="emit('done')" />
    </div>
  </div>
</template>
