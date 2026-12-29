<script setup>
import { computed, ref, watch } from 'vue'
import FileDetail from './FileDetail.vue'
import WikiBrowser from './WikiBrowser.vue'
import { api } from '../api.js'

const selected = ref(null)
const sourceFile = ref(null)
const sourceError = ref('')
let sourceRequest = 0

const openWikiSource = async ({ id }) => {
  sourceError.value = ''
  const request = ++sourceRequest
  try {
    const file = await api.getFile(id)
    if (request === sourceRequest) sourceFile.value = file
  } catch (error) {
    if (request === sourceRequest) sourceError.value = error.message
  }
}

const chooseResult = (result) => {
  sourceFile.value = null
  sourceError.value = ''
  sourceRequest++
  selected.value = result
}

const kbFilter = ref('')
const typeFilter = ref('')
const sortBy = ref('relevance')

const formatDate = (timestamp) => {
  if (!timestamp) return '-'
  return new Date(timestamp * 1000).toLocaleString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
}

const isImageFile = (filename) => {
  if (!filename) return false
  return /\.(jpg|jpeg|png|gif|bmp|webp|tiff|tif|svg|ico|heic|heif)$/i.test(
    filename,
  )
}

const resultKind = (result) => {
  if (result.wiki) return { id: 'wiki', label: 'Wiki' }
  if (isImageFile(result.file?.filename)) return { id: 'image', label: '图片' }
  return { id: 'doc', label: '文档' }
}

const escapeRegex = (str) => str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

const highlightSegments = (text, query) => {
  const source = String(text || '')
  const terms = String(query || '')
    .trim()
    .split(/\s+/)
    .filter((t) => t.length >= 1)
    .slice(0, 6)
  if (!source || !terms.length) return [{ text: source, hit: false }]
  const pattern = new RegExp(`(${terms.map(escapeRegex).join('|')})`, 'gi')
  return source
    .split(pattern)
    .filter(Boolean)
    .map((part) => ({
      text: part,
      hit: terms.some((t) => t.toLowerCase() === part.toLowerCase()),
    }))
}

const props = defineProps({
  searched: Boolean,
  failed: Boolean,
  query: {
    type: String,
    default: '',
  },
  results: {
    type: Array,
    default: () => [],
  },
  loading: {
    type: Boolean,
    default: false,
  },
})

const knowledgeBases = computed(() =>
  [...new Set(props.results.map((item) => item.kb?.name).filter(Boolean))].sort(),
)
const resultScore = (item) => Number(item.score ?? item.judge_score ?? item.relevance ?? 0)
const formatScore = (item) => {
  const score = resultScore(item)
  if (!score || Number.isNaN(score)) return ''
  return score <= 1 ? `${Math.round(score * 100)}%` : score.toFixed(2)
}

const filteredResults = computed(() => {
  const items = props.results.filter((item) => {
    if (kbFilter.value && item.kb?.name !== kbFilter.value) return false
    if (typeFilter.value === 'image' && !isImageFile(item.file?.filename)) return false
    if (typeFilter.value === 'wiki' && !item.wiki) return false
    if (typeFilter.value === 'document' && (item.wiki || isImageFile(item.file?.filename))) return false
    return true
  })
  return [...items].sort((a, b) =>
    sortBy.value === 'newest'
      ? Number(b.file?.created_at || 0) - Number(a.file?.created_at || 0)
      : resultScore(b) - resultScore(a),
  )
})

const selectedIndex = computed(() => filteredResults.value.indexOf(selected.value))
const selectOffset = (offset) => {
  const next = selectedIndex.value + offset
  if (next >= 0 && next < filteredResults.value.length) chooseResult(filteredResults.value[next])
}

const handleWorkspaceKeydown = (event) => {
  if (!selected.value) return
  if (event.key === 'Escape') {
    selected.value = null
  } else if (event.key === 'ArrowDown' && selectedIndex.value < filteredResults.value.length - 1) {
    event.preventDefault()
    selectOffset(1)
  } else if (event.key === 'ArrowUp' && selectedIndex.value > 0) {
    event.preventDefault()
    selectOffset(-1)
  }
}

watch(
  () => props.results,
  () => {
    selected.value = null
    sourceFile.value = null
    sourceError.value = ''
    sourceRequest++
  },
)
</script>

<template>
  <div
    class="search-results results-workspace"
    :class="{ 'with-preview': selected?.file || sourceFile }"
    @keydown="handleWorkspaceKeydown"
  >
    <div class="min-w-0">
      <!-- Loading Skeleton -->
      <div v-if="loading" class="space-y-3" role="status" aria-label="正在搜索">
        <div v-for="i in 4" :key="i" class="skeleton-card space-y-3">
          <div class="flex items-center gap-3">
            <div class="skeleton-line w-9 h-9 rounded-lg"></div>
            <div class="skeleton-line w-1/3"></div>
          </div>
          <div class="skeleton-line w-full"></div>
          <div class="skeleton-line w-3/4"></div>
        </div>
      </div>

      <!-- Empty State -->
      <div v-else-if="results.length === 0 && !failed" class="text-center py-12">
        <div class="w-16 h-16 bg-slate-100 rounded-full flex items-center justify-center mx-auto mb-4">
          <svg class="w-8 h-8 text-slate-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path
              stroke-linecap="round"
              stroke-linejoin="round"
              stroke-width="2"
              d="M9.663 17h4.673M12 3v1m6.364 1.636l-.707.707M21 12h-1M4 12H3m3.343-5.657l-.707-.707m2.828 9.9a5 5 0 117.072 0l-.548.547A3.374 3.374 0 0014 18.469V19a2 2 0 11-4 0v-.531c0-.895-.356-1.754-.988-2.386l-.548-.547z"
            />
          </svg>
        </div>
        <p class="text-slate-500">
          {{ searched ? '没有找到相关内容' : '知识就在你的资料里' }}
        </p>
        <p class="text-sm text-slate-400 mt-2">
          {{
            searched
              ? '试试更简短的关键词，或扩大知识库范围。'
              : '输入关键词，查找文档中的内容与出处。'
          }}
        </p>
      </div>

      <p v-else-if="failed" class="text-center py-12 text-slate-500">
        本次搜索未完成，请调整后重试。
      </p>

      <!-- Results -->
      <div v-else class="space-y-3">
        <div class="result-toolbar">
          <p class="tabular-nums">显示 {{ filteredResults.length }} / {{ results.length }} 个结果</p>
          <select v-model="kbFilter" aria-label="按知识库筛选">
            <option value="">所有知识库</option>
            <option v-for="name in knowledgeBases" :key="name" :value="name">{{ name }}</option>
          </select>
          <select v-model="typeFilter" aria-label="按文件类型筛选">
            <option value="">所有类型</option>
            <option value="document">文档</option>
            <option value="image">图片</option>
            <option value="wiki">Wiki</option>
          </select>
          <select v-model="sortBy" aria-label="结果排序">
            <option value="relevance">相关度优先</option>
            <option value="newest">最新上传</option>
          </select>
        </div>

        <div v-if="!filteredResults.length" class="empty-state">当前筛选条件下没有结果。</div>

        <div
          v-for="result in filteredResults"
          :key="result.wiki ? `wiki-${result.wiki.page.id}` : result.id || `${result.file?.id || 'file'}-${result.slice_id || result.slice_ids?.[0] || result.sliceIds?.[0] || result.receivedAt || result.file?.filename || 'result'}`"
          class="result-card group bg-white rounded-xl p-5 border border-slate-200 cursor-pointer"
          :class="{ 'is-selected': selected === result }"
          role="button"
          tabindex="0"
          :aria-label="`查看 ${result.wiki?.page.title || result.file?.filename || '未命名文档'} 的详情`"
          @click="chooseResult(result)"
          @keydown.enter="chooseResult(result)"
          @keydown.space.prevent="chooseResult(result)"
        >
          <div class="flex items-start gap-4">
            <div
              class="w-10 h-10 rounded-lg flex items-center justify-center shrink-0"
              :class="
                resultKind(result).id === 'wiki'
                  ? 'bg-blue-50 text-blue-600'
                  : resultKind(result).id === 'image'
                    ? 'bg-purple-50 text-purple-600'
                    : 'bg-amber-50 text-amber-600'
              "
            >
              <svg v-if="resultKind(result).id === 'wiki'" class="w-5 h-5" fill="none" stroke="currentColor" stroke-width="1.8" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M5 5.5A2.5 2.5 0 0 1 7.5 3H19v14H7.5A2.5 2.5 0 0 0 5 19.5z" />
                <path stroke-linecap="round" stroke-linejoin="round" d="M5 19.5A2.5 2.5 0 0 1 7.5 17H19v4H7.5A2.5 2.5 0 0 1 5 19.5z" />
              </svg>
              <svg v-else-if="resultKind(result).id === 'image'" class="w-5 h-5" fill="none" stroke="currentColor" stroke-width="1.8" viewBox="0 0 24 24" aria-hidden="true">
                <rect x="3" y="5" width="18" height="14" rx="2" />
                <circle cx="8.5" cy="10" r="1.5" />
                <path stroke-linecap="round" stroke-linejoin="round" d="m21 15-5-5L5 19" />
              </svg>
              <svg v-else class="w-5 h-5" fill="none" stroke="currentColor" stroke-width="1.8" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M6 3h8l4 4v14H6zM14 3v5h5M9 13h6M9 17h6" />
              </svg>
            </div>
            <div class="flex-1 min-w-0">
              <div class="flex items-center justify-between gap-2 mb-1">
                <div class="flex items-center gap-2 min-w-0">
                  <h3 class="font-semibold text-slate-800 truncate">
                    <template
                      v-for="(seg, idx) in highlightSegments(result.wiki?.page.title || result.file?.filename || '未命名文档', query)"
                      :key="idx"
                    >
                      <mark v-if="seg.hit" class="search-hit">{{ seg.text }}</mark>
                      <template v-else>{{ seg.text }}</template>
                    </template>
                  </h3>
                  <span
                    class="px-1.5 py-0.5 text-[11px] rounded-md font-medium shrink-0"
                    :class="
                      resultKind(result).id === 'wiki'
                        ? 'bg-blue-50 text-blue-600'
                        : resultKind(result).id === 'image'
                          ? 'bg-purple-50 text-purple-600'
                          : 'bg-slate-100 text-slate-600'
                    "
                  >
                    {{ resultKind(result).label }}
                  </span>
                </div>
                <div class="flex items-center gap-2 shrink-0">
                  <span
                    v-if="formatScore(result)"
                    class="text-[11px] text-slate-400 tabular-nums"
                    title="匹配相关度"
                  >
                    相关度 {{ formatScore(result) }}
                  </span>
                  <svg
                    class="w-4 h-4 text-slate-300 shrink-0 opacity-0 transition-opacity group-hover:opacity-100"
                    fill="none"
                    stroke="currentColor"
                    viewBox="0 0 24 24"
                  >
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7" />
                  </svg>
                </div>
              </div>
              <p class="text-slate-600 text-sm line-clamp-2 mb-2">
                <template
                  v-for="(seg, idx) in highlightSegments(result.content || (isImageFile(result.file?.filename) ? '图片匹配结果' : '无内容预览'), query)"
                  :key="idx"
                >
                  <mark v-if="seg.hit" class="search-hit">{{ seg.text }}</mark>
                  <template v-else>{{ seg.text }}</template>
                </template>
              </p>
              <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-slate-400 tabular-nums">
                <span v-if="result.kb?.name" class="flex items-center gap-1">
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      stroke-width="2"
                      d="M5 19a2 2 0 01-2-2V7a2 2 0 012-2h4l2 2h4a2 2 0 012 2v1M5 19h14a2 2 0 002-2v-5a2 2 0 00-2-2H9a2 2 0 00-2 2v5a2 2 0 01-2 2z"
                    />
                  </svg>
                  {{ result.kb.name }}
                </span>
                <span v-if="result.file?.created_at" class="flex items-center gap-1">
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      stroke-width="2"
                      d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"
                    />
                  </svg>
                  {{ formatDate(result.file.created_at) }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <WikiBrowser
      v-if="selected?.wiki"
      :key="`wiki-${selected.wiki.page.id}`"
      :kb-id="selected.wiki.page.kb_id"
      :initial-slug="selected.wiki.page.slug"
      :title="selected.kb?.name ? `${selected.kb.name} · Wiki` : '知识库 Wiki'"
      @locate-file="openWikiSource"
      @close="selected = null"
    />
    <p v-if="sourceError" role="alert" class="text-red-600">{{ sourceError }}</p>
    <FileDetail v-if="sourceFile" :file="sourceFile" @close="sourceFile = null" />
    <FileDetail
      v-if="selected?.file"
      :file="selected.file"
      :slice-id="selected.slice_id || selected.slice_ids?.[0] || selected.sliceIds?.[0] || selected.id"
      :position="selectedIndex + 1"
      :total="filteredResults.length"
      :has-previous="selectedIndex > 0"
      :has-next="selectedIndex >= 0 && selectedIndex < filteredResults.length - 1"
      @previous="selectOffset(-1)"
      @next="selectOffset(1)"
      @close="selected = null"
    />
  </div>
</template>
