<script setup>
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { api } from '../api'
import { currentKb } from '../store'
import { ArrowUp, ChevronDown, Folder, History, ImagePlus, Search, Trash2, X } from '@lucide/vue'
import IconButton from './IconButton.vue'
import KnowledgeBaseSelector from './KnowledgeBaseSelector.vue'

const props = defineProps({ chatBusy: Boolean })
const emit = defineEmits(['search', 'search-start', 'search-end', 'search-error', 'chat'])

const query = ref('')
const busy = ref(false)
const history = ref([])
const showHistory = ref(false)
const queryLength = computed(() => [...query.value.trim()].length)
try {
  history.value = JSON.parse(
    localStorage.getItem('htknow_search_history') || '[]',
  )
    .filter((x) => typeof x === 'string')
    .slice(0, 6)
} catch {}
const error = ref('')
const imageFile = ref(null)
const imagePreview = ref('')
const imageInput = ref(null)
const isDragOver = ref(false)
let searchController = null
let searchSeq = 0
const canSubmit = computed(() => !busy.value && !props.chatBusy && Boolean(imageFile.value || query.value.trim()))

const localSelectedKb = ref({ id: null, name: '所有知识库' })
const showKbSelector = ref(false)

watch(
  currentKb,
  (newGlobalKb) => {
    localSelectedKb.value = newGlobalKb
  },
  { immediate: true },
)

const handleKbSelect = (kb) => {
  if (kb) {
    localSelectedKb.value = kb
  } else {
    localSelectedKb.value = { id: null, name: '所有知识库' }
  }
  showKbSelector.value = false
}

const clearHistory = () => {
  showHistory.value = false
  history.value = []
  try {
    localStorage.removeItem('htknow_search_history')
  } catch {}
}

const handleSearch = async () => {
  if (!canSubmit.value) return
  showHistory.value = false
  error.value = ''
  if (query.value.trim()) {
    history.value = [
      query.value.trim(),
      ...history.value.filter((x) => x !== query.value.trim()),
    ].slice(0, 6)
    try {
      localStorage.setItem(
        'htknow_search_history',
        JSON.stringify(history.value),
      )
    } catch {}
  }
  searchController?.abort()
  searchController = typeof AbortController !== 'undefined' ? new AbortController() : null
  const seq = ++searchSeq
  busy.value = true
  emit('search-start', query.value.trim())

  try {
    let results = []
    if (imageFile.value) {
      results = searchController
        ? await api.searchImage(
            imageFile.value,
            query.value,
            localSelectedKb.value?.id,
            null,
            searchController.signal,
          )
        : await api.searchImage(
            imageFile.value,
            query.value,
            localSelectedKb.value?.id,
          )
    } else {
      results = searchController
        ? await api.search(
            query.value,
            localSelectedKb.value?.id,
            null,
            searchController.signal,
          )
        : await api.search(query.value, localSelectedKb.value?.id)
    }
    if (seq !== searchSeq) return
    emit('search', results)
  } catch (e) {
    if (seq !== searchSeq || e?.name === 'AbortError') return
    error.value = e.message
    emit('search-error')
    emit('search', [])
  } finally {
    if (seq === searchSeq) {
      busy.value = false
      emit('search-end')
    }
  }
}

const handleSubmit = () => {
  if (!canSubmit.value) return
  if (imageFile.value) return handleSearch()
  if (queryLength.value > 4000) {
    error.value = '问题不能超过 4000 字符'
    return
  }
  error.value = ''
  showHistory.value = false
  emit('chat', { question: query.value.trim(), kbId: localSelectedKb.value?.id ?? null })
  query.value = ''
}

const clearImage = () => {
  if (imagePreview.value) URL.revokeObjectURL(imagePreview.value)
  imagePreview.value = ''
  imageFile.value = null
  if (imageInput.value) imageInput.value.value = ''
}

const attachImageFile = (file) => {
  if (!file || !file.type?.startsWith('image/')) return false
  clearImage()
  imageFile.value = file
  imagePreview.value = URL.createObjectURL(file)
  error.value = ''
  return true
}

const handlePaste = (event) => {
  const items = Array.from(event.clipboardData?.items || [])
  const file = items.find((item) => item.type.startsWith('image/'))?.getAsFile()
  if (!file) return
  event.preventDefault()
  attachImageFile(file)
}

const handleImageInputChange = (event) => {
  const file = event.target?.files?.[0]
  if (file) attachImageFile(file)
}

const handleDrop = (event) => {
  isDragOver.value = false
  const file = Array.from(event.dataTransfer?.files || []).find((item) =>
    item.type?.startsWith('image/'),
  )
  if (file) attachImageFile(file)
}

onBeforeUnmount(() => {
  searchSeq++
  searchController?.abort()
  clearImage()
})

const handleKeydown = (e) => {
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && e.keyCode !== 229) {
    e.preventDefault?.()
    handleSubmit()
  }
}

const askPrompt = (text) => {
  if (!text || busy.value || props.chatBusy) return
  query.value = text
  handleSubmit()
}

const editor = ref(null)
const scopeId = computed(() => localSelectedKb.value?.id ?? null)
const fillPrompt = (text) => {
  query.value = text
  editor.value?.focus()
}

defineExpose({ askPrompt, fillPrompt, scopeId })
</script>

<template>
  <div class="search-layout mx-auto max-w-4xl">
    <KnowledgeBaseSelector
      :show="showKbSelector"
      :selected-id="scopeId"
      root-label="所有知识库"
      @close="showKbSelector = false"
      @select="handleKbSelect"
    />

    <div
      class="search-composer overflow-hidden border border-slate-200 bg-white shadow-sm transition-colors"
      :class="{ 'ring-2 ring-blue-400 border-blue-400': isDragOver }"
      @paste="handlePaste"
      @dragover.prevent="isDragOver = true"
      @dragleave.prevent="isDragOver = false"
      @drop.prevent="handleDrop"
    >
      <div class="composer-input">
        <textarea
          ref="editor"
          v-model="query"
          rows="2"
          aria-label="问题或搜索内容"
          :placeholder="imageFile ? '图片描述（可选）' : '提问或搜索…'"
          class="min-w-0 max-h-48 flex-1 resize-y border-0 bg-transparent px-0 text-base text-slate-800 shadow-none outline-none placeholder:text-slate-400 focus:ring-0"
          @keydown="handleKeydown"
        />
      </div>
      <div class="composer-tools">
        <button
          type="button"
          class="search-scope-chip"
          :title="localSelectedKb.name"
          :aria-label="`选择知识库，当前为${localSelectedKb.name}`"
          aria-haspopup="dialog"
          @click="showKbSelector = true"
        >
          <Folder :size="16" aria-hidden="true" />
          <span v-if="localSelectedKb.id == null" class="min-[360px]:hidden">全部</span>
          <span class="truncate" :class="{ 'max-[360px]:hidden': localSelectedKb.id == null }">{{ localSelectedKb.name }}</span>
          <ChevronDown :size="14" aria-hidden="true" />
        </button>
        <input
          ref="imageInput"
          type="file"
          accept="image/*"
          class="hidden"
          aria-label="选择图片以图搜图"
          @change="handleImageInputChange"
        />
        <IconButton
          :icon="ImagePlus"
          label="上传图片搜索"
          @click="imageInput?.click()"
        />
        <IconButton
          v-if="history.length"
          :icon="History"
          label="最近搜索"
          :aria-expanded="showHistory"
          @click="showHistory = !showHistory"
        />
        <IconButton
          v-if="!imageFile"
          :icon="Search"
          label="仅搜索"
          class="search-only ml-auto"
          :busy="busy"
          :disabled="!canSubmit"
          @click="handleSearch"
        />
        <IconButton
          :icon="imageFile ? Search : ArrowUp"
          class="primary-button composer-submit"
          :class="{ 'ml-auto': imageFile }"
          :label="imageFile ? '搜索图片' : '发送问题'"
          :busy="Boolean(imageFile) && busy"
          :disabled="!canSubmit"
          @click="handleSubmit"
        />
      </div>

      <p v-if="!imageFile && queryLength >= 3600" class="px-4 pb-3 text-right text-xs text-slate-500 tabular-nums"
        :class="{ 'text-red-600': queryLength > 4000 }">
        {{ queryLength }}/4000
      </p>

      <div
        v-if="imageFile"
        class="flex items-center gap-3 border-t border-slate-100 bg-slate-50/60 px-5 py-3"
      >
        <img :src="imagePreview" alt="待搜索的图片" class="h-16 w-16 rounded-lg object-contain" />
        <span class="min-w-0 flex-1 truncate text-xs text-slate-600">
          {{ imageFile.name || '已粘贴图片' }}
        </span>
        <IconButton :icon="X" label="移除图片" @click="clearImage" />
      </div>
    </div>

    <!-- Error message -->
    <p
      v-if="error"
      role="alert"
      class="mt-3 rounded-xl border border-red-200 bg-red-50 px-4 py-2 text-center text-sm text-red-600"
    >
      {{ error }}
    </p>

    <div v-if="showHistory && history.length" class="flex flex-wrap items-center gap-2 mt-3" role="group" aria-label="最近搜索">
      <button
        v-for="term in history"
        :key="term"
        type="button"
        class="truncate max-w-full rounded-full border border-slate-200 bg-white px-3 py-1 text-xs text-slate-600 hover:bg-slate-50 hover:border-slate-300 transition"
        :title="term"
        @click="query = term; handleSearch()"
      >
        {{ term }}
      </button>
      <IconButton :icon="Trash2" class="compact danger" label="清空搜索历史" @click="clearHistory" />
    </div>
  </div>
</template>
