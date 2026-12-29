<script setup>
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { api } from '../api'
import { currentKb } from '../store'
import KnowledgeBaseSelector from './KnowledgeBaseSelector.vue'

const props = defineProps({ chatBusy: Boolean })
const emit = defineEmits(['search', 'search-start', 'search-end', 'search-error', 'chat'])

const query = ref('')
const busy = ref(false)
const history = ref([])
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
  history.value = []
  try {
    localStorage.removeItem('htknow_search_history')
  } catch {}
}

const handleSearch = async () => {
  if (!canSubmit.value) return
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
  if ([...query.value.trim()].length > 4000) {
    error.value = '问题不能超过 4000 字符，请精简后发送。'
    return
  }
  error.value = ''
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

if (typeof defineExpose === 'function') {
  defineExpose({ askPrompt })
}
</script>

<template>
  <div class="search-layout mx-auto max-w-4xl">
    <KnowledgeBaseSelector
      :show="showKbSelector"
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
      <!-- Search input row -->
      <div class="flex items-center gap-3 px-4 py-3 sm:px-5">
        <div
          class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-slate-100 text-slate-500"
        >
          <svg
            class="h-5 w-5"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              stroke-linecap="round"
              stroke-linejoin="round"
              stroke-width="1.8"
              d="m21 21-4.35-4.35m1.35-5.15a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0Z"
            />
          </svg>
        </div>
        <textarea
          v-model="query"
          rows="2"
          aria-label="问题或搜索内容"
          :placeholder="imageFile ? '补充图片描述（可选）' : '向知识库提问，或点击「仅搜索」查找资料'"
          class="min-w-0 max-h-48 flex-1 resize-y border-0 bg-transparent px-0 text-base text-slate-800 shadow-none outline-none placeholder:text-slate-400 focus:ring-0"
          @keydown="handleKeydown"
        />
        <input
          ref="imageInput"
          type="file"
          accept="image/*"
          class="hidden"
          aria-label="选择图片以图搜图"
          @change="handleImageInputChange"
        />
        <button
          type="button"
          class="plain-button shrink-0"
          title="上传或粘贴图片进行以图搜图"
          aria-label="上传图片搜索"
          @click="imageInput?.click()"
        >
          <svg class="h-5 w-5" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
            <rect x="3" y="5" width="18" height="14" rx="2" stroke-width="1.8" />
            <circle cx="8.5" cy="10" r="1.5" stroke-width="1.8" />
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" d="m21 15-5-5L5 19" />
          </svg>
        </button>
        <button type="button" class="secondary-button shrink-0" :disabled="!canSubmit" @click="handleSearch">仅搜索</button>
        <button
          type="button"
          :disabled="!canSubmit"
          class="primary-button button-icon shrink-0"
          :aria-label="imageFile ? '搜索图片' : '发送问题'"
          @click="handleSubmit"
        >
          <svg
            class="h-5 w-5"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              stroke-linecap="round"
              stroke-linejoin="round"
              stroke-width="2"
              d="M12 19V5m-6 6 6-6 6 6"
            />
          </svg>
        </button>
      </div>

      <div class="flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 bg-slate-50/60 px-4 py-2 sm:px-5">
        <span class="text-xs text-slate-400">Enter 发送 · Shift+Enter 换行 · 支持上传/粘贴/拖拽图片搜索<span v-if="!imageFile && query.length" :class="{ 'text-red-600': [...query.trim()].length > 4000 }"> · {{ [...query.trim()].length }}/4000</span></span>
        <!-- Scope chip -->
        <button
          type="button"
          class="search-scope-chip"
          @click="showKbSelector = true"
        >
          <svg class="h-3 w-3" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 7v10a2 2 0 002 2h14a2 2 0 002-2V9a2 2 0 00-2-2h-6l-2-2H5a2 2 0 00-2 2z" />
          </svg>
          {{ localSelectedKb.name }}
        </button>
      </div>

      <div
        v-if="imageFile"
        class="flex items-center gap-3 border-t border-slate-100 bg-slate-50/60 px-5 py-3"
      >
        <img :src="imagePreview" alt="待搜索的图片" class="h-16 w-16 rounded-lg object-contain" />
        <span class="min-w-0 flex-1 truncate text-xs text-slate-600">
          {{ imageFile.name || '已粘贴图片' }}
        </span>
        <button type="button" class="plain-button" @click="clearImage">移除图片</button>
      </div>
    </div>

    <!-- Error message -->
    <p
      v-if="error"
      class="mt-3 rounded-xl border border-red-200 bg-red-50 px-4 py-2 text-center text-sm text-red-600"
    >
      {{ error }}
    </p>

    <!-- Search history -->
    <div v-if="history.length" class="flex flex-wrap items-center gap-2 mt-3">
      <span class="text-xs text-slate-400">最近搜索</span>
      <button
        v-for="term in history"
        :key="term"
        class="rounded-full border border-slate-200 bg-white px-3 py-1 text-xs text-slate-600 hover:bg-slate-50 hover:border-slate-300 transition"
        @click="
          () => {
            query = term
            handleSearch()
          }
        "
      >
        {{ term }}
      </button>
      <button
        class="text-xs text-slate-400 hover:text-slate-600 transition"
        aria-label="清空搜索历史"
        @click="clearHistory()"
      >
        清空
      </button>
    </div>
  </div>
</template>
