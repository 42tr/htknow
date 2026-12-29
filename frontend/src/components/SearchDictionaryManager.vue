<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { api } from '../api'
import { confirmDialog } from '../feedback'
import BaseModal from './BaseModal.vue'
import LibraryWave from './LibraryWave.vue'
import Pagination from './Pagination.vue'

const props = defineProps({
  active: {
    type: Boolean,
    default: true,
  },
})

const loading = ref(false)
const statusLoading = ref(false)
const busy = ref(false)
const publishLoading = ref(false)
const error = ref('')
const success = ref('')
const activeSection = ref('lexicon') // lexicon | synonym
const showRebuildDetails = ref(false)
const pendingChanges = ref(Number(localStorage.getItem('htknow_lexicon_pending') || 0))
const selectedLexicons = ref([])
const selectedSynonyms = ref([])
const batchProgress = ref(null)
const markLexiconChanged = () => {
  pendingChanges.value++
  localStorage.setItem('htknow_lexicon_pending', String(pendingChanges.value))
}

const lexiconQuery = ref('')
const lexiconEnabledFilter = ref('all')
const lexicons = ref([])
const lexiconTotal = ref(0)
const lexiconPage = ref(1)
const lexiconPageSize = ref(20)
const newLexiconTerm = ref('')
const newLexiconFreq = ref('')
const newLexiconTag = ref('')
const newLexiconEnabled = ref(true)

const synonymQuery = ref('')
const synonymEnabledFilter = ref('all')
const synonyms = ref([])
const synonymTotal = ref(0)
const synonymPage = ref(1)
const synonymPageSize = ref(20)
const newSynonymTerm = ref('')
const newSynonymValue = ref('')
const newSynonymWeight = ref('1')
const newSynonymBidirectional = ref(true)
const newSynonymEnabled = ref(true)

const editDialog = ref(null)
const editForm = ref({
  term: '',
  synonym: '',
  freq: '',
  tag: '',
  weight: 1,
  bidirectional: true,
  enabled: true,
})

const rebuildStatus = ref({
  job_id: null,
  status: 'idle',
  phase: '',
  total_docs: 0,
  processed_docs: 0,
  progress_pct: 0,
  elapsed_secs: null,
  eta_secs: null,
  updated_at: null,
  started_at: null,
  finished_at: null,
  error: null,
})

let statusPollTimer = null

const resolveEnabledFilter = (value) => {
  if (value === 'enabled') return true
  if (value === 'disabled') return false
  return undefined
}

const progressPercent = computed(() => {
  const pct = Number(rebuildStatus.value?.progress_pct || 0)
  if (Number.isNaN(pct)) return 0
  return Math.max(0, Math.min(100, pct))
})

const progressText = computed(() => {
  const total = Number(rebuildStatus.value?.total_docs || 0)
  const processed = Number(rebuildStatus.value?.processed_docs || 0)
  if (total <= 0) return '0 / 0'
  return `${Math.min(processed, total)} / ${total}`
})

const isRebuilding = computed(() => rebuildStatus.value?.status === 'running')
const rebuildLabel = computed(() => {
  const status = rebuildStatus.value?.status || 'idle'
  return { idle: '空闲', running: '重建中', completed: '已完成', failed: '失败' }[status] || status
})
const statusBadgeClass = computed(() => {
  if (rebuildStatus.value?.status === 'running') return 'bg-amber-50 text-amber-700 border-amber-200'
  if (rebuildStatus.value?.status === 'completed') return 'bg-emerald-50 text-emerald-700 border-emerald-200'
  if (rebuildStatus.value?.status === 'failed') return 'bg-red-50 text-red-700 border-red-200'
  return 'bg-slate-50 text-slate-600 border-slate-200'
})

const formatSecs = (value) => {
  if (value === null || value === undefined) return '-'
  const total = Math.max(0, Number(value))
  if (total < 60) return `${total}s`
  const minutes = Math.floor(total / 60)
  const seconds = total % 60
  if (minutes < 60) return `${minutes}m ${seconds}s`
  const hours = Math.floor(minutes / 60)
  const remMinutes = minutes % 60
  return `${hours}h ${remMinutes}m`
}

const formatTime = (value) => {
  if (!value) return '-'
  const date = new Date(Number(value) * 1000)
  if (Number.isNaN(date.getTime())) return '-'
  return date.toLocaleString()
}

const clearTips = () => {
  error.value = ''
  success.value = ''
}

const refreshStatus = async ({ silent = false } = {}) => {
  if (!silent) statusLoading.value = true
  try {
    rebuildStatus.value = await api.getIndexRebuildStatus()
  } catch (e) {
    if (!silent) error.value = e?.message || '获取重建状态失败'
  } finally {
    if (!silent) statusLoading.value = false
  }
}

const refreshLexicons = async ({ resetPage = false } = {}) => {
  if (resetPage) lexiconPage.value = 1
  selectedLexicons.value = []
  const data = await api.listLexicons({
    q: lexiconQuery.value.trim() || undefined,
    enabled: resolveEnabledFilter(lexiconEnabledFilter.value),
    limit: lexiconPageSize.value,
    offset: (lexiconPage.value - 1) * lexiconPageSize.value,
  })
  lexicons.value = data?.items || []
  lexiconTotal.value = Number(data?.total || 0)
  const maxPage = Math.max(1, Math.ceil(lexiconTotal.value / lexiconPageSize.value))
  if (lexiconPage.value > maxPage) {
    lexiconPage.value = maxPage
    await refreshLexicons()
  }
}

const refreshSynonyms = async ({ resetPage = false } = {}) => {
  if (resetPage) synonymPage.value = 1
  selectedSynonyms.value = []
  const data = await api.listSynonyms({
    q: synonymQuery.value.trim() || undefined,
    enabled: resolveEnabledFilter(synonymEnabledFilter.value),
    limit: synonymPageSize.value,
    offset: (synonymPage.value - 1) * synonymPageSize.value,
  })
  synonyms.value = data?.items || []
  synonymTotal.value = Number(data?.total || 0)
  const maxPage = Math.max(1, Math.ceil(synonymTotal.value / synonymPageSize.value))
  if (synonymPage.value > maxPage) {
    synonymPage.value = maxPage
    await refreshSynonyms()
  }
}

const refreshAll = async () => {
  loading.value = true
  clearTips()
  try {
    await Promise.all([refreshLexicons(), refreshSynonyms(), refreshStatus()])
  } catch (e) {
    error.value = e?.message || '加载失败'
  } finally {
    loading.value = false
  }
}

const submitLexicon = async () => {
  if (busy.value) return
  clearTips()
  const term = String(newLexiconTerm.value ?? '').trim()
  if (!term) {
    error.value = '词条不能为空'
    return
  }
  const freqRaw = String(newLexiconFreq.value ?? '').trim()
  let freq
  if (freqRaw) {
    freq = Number(freqRaw)
    if (!Number.isInteger(freq) || freq <= 0) {
      error.value = '词频必须是正整数'
      return
    }
  }

  busy.value = true
  try {
    const payload = {
      term,
      enabled: newLexiconEnabled.value,
    }
    if (freq) payload.freq = freq
    const tag = String(newLexiconTag.value ?? '').trim()
    if (tag) payload.tag = tag
    await api.createLexicon(payload)
    newLexiconTerm.value = ''
    newLexiconFreq.value = ''
    newLexiconTag.value = ''
    newLexiconEnabled.value = true
    success.value = '词条已保存（待发布后生效）'
    markLexiconChanged()
    await refreshLexicons()
  } catch (e) {
    error.value = e?.message || '新增词条失败'
  } finally {
    busy.value = false
  }
}

const editLexicon = (item) => {
  clearTips()
  editDialog.value = { type: 'lexicon', item }
  editForm.value = {
    term: item.term || '',
    freq: item.freq ?? '',
    tag: item.tag || '',
    enabled: Boolean(item.enabled),
  }
}

const editSynonym = (item) => {
  clearTips()
  editDialog.value = { type: 'synonym', item }
  editForm.value = {
    term: item.term || '',
    synonym: item.synonym || '',
    weight: item.weight ?? 1,
    bidirectional: Boolean(item.bidirectional),
    enabled: Boolean(item.enabled),
  }
}

const closeEditDialog = () => {
  if (!busy.value) editDialog.value = null
}

const submitEdit = async () => {
  if (!editDialog.value || busy.value) return
  const form = editForm.value
  if (!String(form.term || '').trim()) {
    error.value = '原词不能为空'
    return
  }
  busy.value = true
  try {
    if (editDialog.value.type === 'lexicon') {
      const payload = {
        term: String(form.term).trim(),
        enabled: Boolean(form.enabled),
        tag: String(form.tag || '').trim(),
      }
      if (String(form.freq || '').trim()) {
        const freq = Number(form.freq)
        if (!Number.isInteger(freq) || freq <= 0) {
          error.value = '词频必须是正整数'
          busy.value = false
          return
        }
        payload.freq = freq
      }
      await api.updateLexicon(editDialog.value.item.id, payload)
      success.value = '词条已更新（待发布后生效）'
      markLexiconChanged()
      await refreshLexicons()
    } else {
      const synonym = String(form.synonym || '').trim()
      const weight = Number(form.weight)
      if (!synonym) {
        error.value = '同义词不能为空'
        busy.value = false
        return
      }
      if (!Number.isFinite(weight) || weight <= 0) {
        error.value = '权重必须大于 0'
        busy.value = false
        return
      }
      await api.updateSynonym(editDialog.value.item.id, {
        term: String(form.term).trim(),
        synonym,
        weight,
        bidirectional: Boolean(form.bidirectional),
        enabled: Boolean(form.enabled),
      })
      success.value = '同义词已更新'
      await refreshSynonyms()
    }
    editDialog.value = null
  } catch (e) {
    error.value = e?.message || '更新失败'
  } finally {
    busy.value = false
  }
}

const toggleLexicon = async (item) => {
  if (busy.value) return
  clearTips()
  busy.value = true
  try {
    await api.toggleLexiconEnabled(item.id, !item.enabled)
    success.value = '词条状态已更新（待发布后生效）'
    markLexiconChanged()
    await refreshLexicons()
  } catch (e) {
    error.value = e?.message || '更新状态失败'
  } finally {
    busy.value = false
  }
}

const deleteLexicon = async (item) => {
  clearTips()
  busy.value = true
  try {
    await api.deleteLexicon(item.id)
    success.value = '词条已删除（待发布后生效）'
    markLexiconChanged()
    await refreshLexicons()
  } catch (e) {
    error.value = e?.message || '删除词条失败'
  } finally {
    busy.value = false
  }
}

const submitSynonym = async () => {
  if (busy.value) return
  clearTips()
  const term = newSynonymTerm.value.trim()
  const synonym = newSynonymValue.value.trim()
  if (!term || !synonym) {
    error.value = '原词和同义词不能为空'
    return
  }
  const weight = Number(newSynonymWeight.value)
  if (!Number.isFinite(weight) || weight <= 0) {
    error.value = '权重必须大于 0'
    return
  }

  busy.value = true
  try {
    await api.createSynonym({
      term,
      synonym,
      weight,
      bidirectional: newSynonymBidirectional.value,
      enabled: newSynonymEnabled.value,
    })
    newSynonymTerm.value = ''
    newSynonymValue.value = ''
    newSynonymWeight.value = '1'
    newSynonymBidirectional.value = true
    newSynonymEnabled.value = true
    success.value = '同义词已保存（查询立即生效）'
    await refreshSynonyms()
  } catch (e) {
    error.value = e?.message || '新增同义词失败'
  } finally {
    busy.value = false
  }
}

const toggleSynonym = async (item) => {
  if (busy.value) return
  clearTips()
  busy.value = true
  try {
    await api.toggleSynonymEnabled(item.id, !item.enabled)
    success.value = '同义词状态已更新'
    await refreshSynonyms()
  } catch (e) {
    error.value = e?.message || '更新状态失败'
  } finally {
    busy.value = false
  }
}

const deleteSynonym = async (item) => {
  clearTips()
  busy.value = true
  try {
    await api.deleteSynonym(item.id)
    success.value = '同义词已删除'
    await refreshSynonyms()
  } catch (e) {
    error.value = e?.message || '删除同义词失败'
  } finally {
    busy.value = false
  }
}

const requestDelete = async (type, item) => {
  const confirmed = await confirmDialog({
    title: type === 'lexicon' ? '删除词条' : '删除同义词',
    message:
      type === 'lexicon'
        ? `确定删除词条「${item.term}」吗？此操作无法撤销。`
        : `确定删除同义词「${item.term} → ${item.synonym}」吗？此操作无法撤销。`,
    confirmText: '删除',
    danger: true,
  })
  if (!confirmed) return
  if (type === 'lexicon') await deleteLexicon(item)
  else await deleteSynonym(item)
}

const batchSetEnabled = async (type, enabled) => {
  const ids = type === 'lexicon' ? selectedLexicons.value : selectedSynonyms.value
  if (!ids.length || busy.value) return
  busy.value = true
  batchProgress.value = { done: 0, total: 0, action: enabled ? '启用' : '停用' }
  clearTips()
  try {
    const items = (type === 'lexicon' ? lexicons.value : synonyms.value).filter(
      (item) => ids.includes(item.id) && item.enabled !== enabled,
    )
    batchProgress.value.total = items.length
    const outcomes = await Promise.allSettled(
      items.map((item) => {
        const task =
          type === 'lexicon'
            ? api.toggleLexiconEnabled(item.id, enabled)
            : api.toggleSynonymEnabled(item.id, enabled)
        return task.finally(() => {
          batchProgress.value.done++
        })
      }),
    )
    const failed = outcomes.filter((result) => result.status === 'rejected').length
    const succeeded = items.length - failed
    if (type === 'lexicon' && succeeded) {
      pendingChanges.value += succeeded
      localStorage.setItem('htknow_lexicon_pending', String(pendingChanges.value))
    }
    selectedLexicons.value = []
    selectedSynonyms.value = []
    await (type === 'lexicon' ? refreshLexicons() : refreshSynonyms())
    success.value = `已${enabled ? '启用' : '停用'} ${succeeded} 条记录${failed ? `，${failed} 条失败` : ''}`
  } catch (e) {
    error.value = e?.message || '批量操作失败'
  } finally {
    busy.value = false
    setTimeout(() => {
      batchProgress.value = null
    }, 1200)
  }
}

const requestBatchDelete = async (type) => {
  const count = type === 'lexicon' ? selectedLexicons.value.length : selectedSynonyms.value.length
  if (!count) return
  const confirmed = await confirmDialog({
    title: `批量删除${type === 'lexicon' ? '词条' : '同义词'}`,
    message: `确定删除选中的 ${count} 条记录吗？此操作无法撤销。`,
    confirmText: '删除',
    danger: true,
  })
  if (confirmed) await batchDelete(type)
}

const batchDelete = async (type) => {
  const ids = [...(type === 'lexicon' ? selectedLexicons.value : selectedSynonyms.value)]
  if (!ids.length || busy.value) return
  busy.value = true
  batchProgress.value = { done: 0, total: ids.length, action: '删除' }
  clearTips()
  try {
    const outcomes = await Promise.allSettled(
      ids.map((id) => {
        const task = type === 'lexicon' ? api.deleteLexicon(id) : api.deleteSynonym(id)
        return task.finally(() => {
          batchProgress.value.done++
        })
      }),
    )
    const failed = outcomes.filter((result) => result.status === 'rejected').length
    const succeeded = ids.length - failed
    if (type === 'lexicon' && succeeded) {
      pendingChanges.value += succeeded
      localStorage.setItem('htknow_lexicon_pending', String(pendingChanges.value))
    }
    selectedLexicons.value = []
    selectedSynonyms.value = []
    await (type === 'lexicon' ? refreshLexicons() : refreshSynonyms())
    success.value = `已删除 ${succeeded} 条记录${failed ? `，${failed} 条失败` : ''}`
  } catch (e) {
    error.value = e?.message || '批量删除失败'
  } finally {
    busy.value = false
    setTimeout(() => {
      batchProgress.value = null
    }, 1200)
  }
}

const publishLexicon = async () => {
  if (publishLoading.value) return
  clearTips()
  publishLoading.value = true
  try {
    const resp = await api.publishLexicon()
    success.value = `发布成功，已启动重建任务 #${resp.job_id}`
    pendingChanges.value = 0
    localStorage.removeItem('htknow_lexicon_pending')
    await refreshStatus()
  } catch (e) {
    error.value = e?.message || '发布失败'
  } finally {
    publishLoading.value = false
  }
}

const stopStatusPolling = () => {
  if (statusPollTimer) {
    clearInterval(statusPollTimer)
    statusPollTimer = null
  }
}

const syncStatusPolling = () => {
  if (props.active && isRebuilding.value) {
    if (!statusPollTimer) {
      statusPollTimer = setInterval(() => {
        if (!document.hidden && props.active) refreshStatus({ silent: true })
      }, 3000)
    }
  } else {
    stopStatusPolling()
  }
}

watch([() => props.active, isRebuilding], ([active]) => {
  if (active) refreshStatus({ silent: true })
  syncStatusPolling()
})

onMounted(async () => {
  await refreshAll()
  syncStatusPolling()
})

onBeforeUnmount(stopStatusPolling)
</script>

<template>
  <div class="dictionary-page space-y-5">
    <header class="dictionary-hero">
      <LibraryWave />
      <div class="library-caption">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
          <path d="M4 19V5a2 2 0 0 1 2-2h14v18H6a2 2 0 0 1 0-4h14M9 8h7m-7 4h5"/>
        </svg>
        检索设置
      </div>
      <h1>词表与同义词</h1>
      <p>词表改动在发布并重建索引后生效。同义词保存后立即生效。</p>
    </header>
    <div class="dict-status-banner" :class="{ 'has-pending': pendingChanges > 0 }">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2.5">
            <strong>索引状态</strong>
            <span :class="['inline-flex px-2.5 py-0.5 rounded-full border text-xs font-medium', statusBadgeClass]">
              {{ rebuildLabel }}
            </span>
            <span v-if="pendingChanges" class="pending-changes tabular-nums">
              {{ pendingChanges }} 项待发布
            </span>
          </div>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            class="plain-button text-xs"
            :aria-expanded="showRebuildDetails || isRebuilding"
            @click="showRebuildDetails = !showRebuildDetails"
          >
            {{ showRebuildDetails ? '收起详情' : '任务详情' }}
          </button>
          <button
            type="button"
            class="secondary-button button-sm"
            :disabled="loading || busy || publishLoading"
            @click="refreshAll"
          >
            刷新
          </button>
          <button
            type="button"
            class="primary-button button-sm"
            :disabled="publishLoading || isRebuilding || !pendingChanges"
            @click="publishLexicon"
          >
            {{ publishLoading ? '发布中...' : '发布并重建索引' }}
          </button>
        </div>
      </div>

      <div v-if="isRebuilding || showRebuildDetails" class="pt-2.5 border-t border-slate-200/70 space-y-2.5">
        <div>
          <div class="flex justify-between text-xs text-slate-500 mb-1 tabular-nums">
            <span>阶段：{{ rebuildStatus.phase || '-' }} · 进度 {{ progressText }}</span>
            <span>{{ progressPercent.toFixed(1) }}%</span>
          </div>
          <div class="w-full h-2 bg-slate-100 rounded-full overflow-hidden">
            <div class="h-full bg-blue-600 transition-all" :style="{ width: `${progressPercent}%` }" />
          </div>
        </div>
        <div class="grid grid-cols-2 sm:grid-cols-5 gap-2 text-xs tabular-nums">
          <div class="rounded-lg bg-slate-50 px-3 py-1.5">
            <span class="text-slate-400">任务 ID：</span>
            <span class="text-slate-700">{{ rebuildStatus.job_id ?? '-' }}</span>
          </div>
          <div class="rounded-lg bg-slate-50 px-3 py-1.5">
            <span class="text-slate-400">已运行：</span>
            <span class="text-slate-700">{{ formatSecs(rebuildStatus.elapsed_secs) }}</span>
          </div>
          <div class="rounded-lg bg-slate-50 px-3 py-1.5">
            <span class="text-slate-400">ETA：</span>
            <span class="text-slate-700">{{ formatSecs(rebuildStatus.eta_secs) }}</span>
          </div>
          <div class="rounded-lg bg-slate-50 px-3 py-1.5">
            <span class="text-slate-400">开始：</span>
            <span class="text-slate-700">{{ formatTime(rebuildStatus.started_at) }}</span>
          </div>
          <div class="rounded-lg bg-slate-50 px-3 py-1.5">
            <span class="text-slate-400">更新：</span>
            <span class="text-slate-700">{{ formatTime(rebuildStatus.updated_at) }}</span>
          </div>
        </div>
      </div>

      <p v-if="statusLoading" class="text-xs text-slate-500 m-0">状态刷新中...</p>
      <p v-if="rebuildStatus.error" class="text-sm text-red-600 bg-red-50 border border-red-100 rounded-lg p-2.5 m-0">
        {{ rebuildStatus.error }}
      </p>
      <p v-if="success" class="text-sm text-emerald-700 bg-emerald-50 border border-emerald-100 rounded-lg p-2.5 m-0">
        {{ success }}
      </p>
      <p v-if="error" role="alert" class="text-sm text-red-700 bg-red-50 border border-red-100 rounded-lg p-2.5 m-0">
        {{ error }}
      </p>
    </div>

    <!-- Full-width tabs for Lexicon vs Synonym -->
    <div class="dictionary-body bg-white rounded-2xl border border-slate-200 overflow-hidden">
      <div class="view-tabs dict-tabs px-6" role="tablist" aria-label="词典模块切换">
        <button
          type="button"
          role="tab"
          :aria-selected="activeSection === 'lexicon'"
          :class="{ active: activeSection === 'lexicon' }"
          @click="activeSection = 'lexicon'"
        >
          词表管理 <span class="text-xs opacity-70 tabular-nums">({{ lexiconTotal }})</span>
        </button>
        <button
          type="button"
          role="tab"
          :aria-selected="activeSection === 'synonym'"
          :class="{ active: activeSection === 'synonym' }"
          @click="activeSection = 'synonym'"
        >
          同义词管理 <span class="text-xs opacity-70 tabular-nums">({{ synonymTotal }})</span>
        </button>
      </div>

      <section v-if="activeSection === 'lexicon'" class="p-6 space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-2 flex-1">
            <input
              v-model="lexiconQuery"
              type="text"
              class="min-w-[200px] flex-1 max-w-sm px-3 py-2 border border-slate-200 rounded-lg text-sm"
              placeholder="搜索词条"
              @keyup.enter="refreshLexicons({ resetPage: true })"
            />
            <select v-model="lexiconEnabledFilter" aria-label="按启用状态筛选词表" class="px-3 py-2 border border-slate-200 rounded-lg text-sm">
              <option value="all">全部状态</option>
              <option value="enabled">仅启用</option>
              <option value="disabled">仅停用</option>
            </select>
            <button
              type="button"
              class="secondary-button button-sm"
              @click="refreshLexicons({ resetPage: true })"
            >
              筛选
            </button>
          </div>
          <span class="text-xs text-slate-500 tabular-nums">共 {{ lexiconTotal }} 条</span>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)_minmax(0,1fr)_auto_auto] gap-2 p-3 rounded-xl bg-slate-50 border border-slate-200">
          <input v-model="newLexiconTerm" type="text" class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white" placeholder="新增词条" />
          <input v-model="newLexiconFreq" type="number" min="1" class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white" placeholder="词频 (可选)" />
          <input v-model="newLexiconTag" type="text" class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white" placeholder="词性 (可选)" />
          <label class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white flex items-center gap-2 whitespace-nowrap">
            <input v-model="newLexiconEnabled" type="checkbox" />
            启用
          </label>
          <button
            type="button"
            class="primary-button button-sm"
            :disabled="busy"
            @click="submitLexicon"
          >
            ＋ 新增词条
          </button>
        </div>

        <div v-if="selectedLexicons.length" class="batch-toolbar">
          <span class="tabular-nums">已选择 {{ selectedLexicons.length }} 项</span>
          <span v-if="batchProgress" class="tabular-nums">{{ batchProgress.action }}中 {{ batchProgress.done }} / {{ batchProgress.total }}</span>
          <button type="button" :disabled="busy" @click="batchSetEnabled('lexicon', true)">启用</button>
          <button type="button" :disabled="busy" @click="batchSetEnabled('lexicon', false)">停用</button>
          <button type="button" class="text-red-600" :disabled="busy" @click="requestBatchDelete('lexicon')">删除</button>
          <button type="button" :disabled="busy" @click="selectedLexicons = []">取消选择</button>
        </div>

        <div class="dictionary-table border border-slate-200 rounded-xl overflow-auto">
          <table class="w-full text-sm">
            <thead class="bg-slate-50 text-slate-500">
              <tr>
                <th class="px-3 py-2.5 w-10">
                  <input
                    type="checkbox"
                    aria-label="选择全部词条"
                    :checked="lexicons.length > 0 && selectedLexicons.length === lexicons.length"
                    @change="selectedLexicons = $event.target.checked ? lexicons.map((item) => item.id) : []"
                  />
                </th>
                <th class="text-left px-3 py-2.5">词条</th>
                <th class="text-left px-3 py-2.5">词频</th>
                <th class="text-left px-3 py-2.5">词性</th>
                <th class="text-left px-3 py-2.5">状态</th>
                <th class="text-right px-3 py-2.5">操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="lexicons.length === 0">
                <td colspan="6" class="px-3 py-8 text-center text-slate-400">暂无词表数据</td>
              </tr>
              <tr v-for="item in lexicons" :key="item.id" class="border-t border-slate-100 hover:bg-slate-50/60">
                <td class="px-3 py-2.5">
                  <input v-model="selectedLexicons" type="checkbox" :value="item.id" :aria-label="`选择词条 ${item.term}`" />
                </td>
                <td class="px-3 py-2.5 text-slate-800 font-medium break-all">{{ item.term }}</td>
                <td class="px-3 py-2.5 text-slate-600 tabular-nums">{{ item.freq ?? '-' }}</td>
                <td class="px-3 py-2.5 text-slate-600">{{ item.tag || '-' }}</td>
                <td class="px-3 py-2.5">
                  <span
                    :class="[
                      'px-2 py-0.5 rounded-full text-xs border',
                      item.enabled
                        ? 'bg-emerald-50 text-emerald-700 border-emerald-200'
                        : 'bg-slate-50 text-slate-500 border-slate-200',
                    ]"
                  >
                    {{ item.enabled ? '启用' : '停用' }}
                  </span>
                </td>
                <td class="px-3 py-2.5">
                  <div class="flex justify-end gap-1.5">
                    <button type="button" class="px-2.5 py-1 text-xs border border-slate-200 rounded hover:bg-slate-50" @click="editLexicon(item)">编辑</button>
                    <button type="button" class="px-2.5 py-1 text-xs border border-slate-200 rounded hover:bg-slate-50" @click="toggleLexicon(item)">
                      {{ item.enabled ? '停用' : '启用' }}
                    </button>
                    <button type="button" class="px-2.5 py-1 text-xs border border-red-200 text-red-600 rounded hover:bg-red-50" @click="requestDelete('lexicon', item)">删除</button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <Pagination
          v-if="lexiconTotal > lexiconPageSize"
          v-model:page="lexiconPage"
          v-model:size="lexiconPageSize"
          :total="lexiconTotal"
          :sizes="[20, 50, 100]"
          @change="refreshLexicons"
        />
      </section>

      <section v-else class="p-6 space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-2 flex-1">
            <input
              v-model="synonymQuery"
              type="text"
              class="min-w-[200px] flex-1 max-w-sm px-3 py-2 border border-slate-200 rounded-lg text-sm"
              placeholder="搜索原词或同义词"
              @keyup.enter="refreshSynonyms({ resetPage: true })"
            />
            <select v-model="synonymEnabledFilter" aria-label="按启用状态筛选同义词" class="px-3 py-2 border border-slate-200 rounded-lg text-sm">
              <option value="all">全部状态</option>
              <option value="enabled">仅启用</option>
              <option value="disabled">仅停用</option>
            </select>
            <button
              type="button"
              class="secondary-button button-sm"
              @click="refreshSynonyms({ resetPage: true })"
            >
              筛选
            </button>
          </div>
          <span class="text-xs text-slate-500 tabular-nums">共 {{ synonymTotal }} 条</span>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1.5fr)_110px_auto_auto_auto] gap-2 p-3 rounded-xl bg-slate-50 border border-slate-200">
          <input v-model="newSynonymTerm" type="text" class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white" placeholder="原词" />
          <input v-model="newSynonymValue" type="text" class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white" placeholder="同义词" />
          <input v-model="newSynonymWeight" type="number" min="0.01" step="0.01" class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white" placeholder="权重" />
          <label class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white flex items-center gap-2 whitespace-nowrap">
            <input v-model="newSynonymBidirectional" type="checkbox" />
            双向
          </label>
          <label class="px-3 py-2 border border-slate-200 rounded-lg text-sm bg-white flex items-center gap-2 whitespace-nowrap">
            <input v-model="newSynonymEnabled" type="checkbox" />
            启用
          </label>
          <button
            type="button"
            class="primary-button button-sm"
            :disabled="busy"
            @click="submitSynonym"
          >
            ＋ 新增同义词
          </button>
        </div>

        <div v-if="selectedSynonyms.length" class="batch-toolbar">
          <span class="tabular-nums">已选择 {{ selectedSynonyms.length }} 项</span>
          <span v-if="batchProgress" class="tabular-nums">{{ batchProgress.action }}中 {{ batchProgress.done }} / {{ batchProgress.total }}</span>
          <button type="button" :disabled="busy" @click="batchSetEnabled('synonym', true)">启用</button>
          <button type="button" :disabled="busy" @click="batchSetEnabled('synonym', false)">停用</button>
          <button type="button" class="text-red-600" :disabled="busy" @click="requestBatchDelete('synonym')">删除</button>
          <button type="button" :disabled="busy" @click="selectedSynonyms = []">取消选择</button>
        </div>

        <div class="dictionary-table border border-slate-200 rounded-xl overflow-auto">
          <table class="w-full text-sm">
            <thead class="bg-slate-50 text-slate-500">
              <tr>
                <th class="px-3 py-2.5 w-10">
                  <input
                    type="checkbox"
                    aria-label="选择全部同义词"
                    :checked="synonyms.length > 0 && selectedSynonyms.length === synonyms.length"
                    @change="selectedSynonyms = $event.target.checked ? synonyms.map((item) => item.id) : []"
                  />
                </th>
                <th class="text-left px-3 py-2.5">原词</th>
                <th class="text-left px-3 py-2.5">同义词</th>
                <th class="text-left px-3 py-2.5">权重</th>
                <th class="text-left px-3 py-2.5">双向</th>
                <th class="text-left px-3 py-2.5">状态</th>
                <th class="text-right px-3 py-2.5">操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="synonyms.length === 0">
                <td colspan="7" class="px-3 py-8 text-center text-slate-400">暂无同义词数据</td>
              </tr>
              <tr v-for="item in synonyms" :key="item.id" class="border-t border-slate-100 hover:bg-slate-50/60">
                <td class="px-3 py-2.5">
                  <input v-model="selectedSynonyms" type="checkbox" :value="item.id" :aria-label="`选择同义词 ${item.term}`" />
                </td>
                <td class="px-3 py-2.5 text-slate-800 font-medium break-all">{{ item.term }}</td>
                <td class="px-3 py-2.5 text-slate-700 break-all">{{ item.synonym }}</td>
                <td class="px-3 py-2.5 text-slate-600 tabular-nums">{{ item.weight }}</td>
                <td class="px-3 py-2.5 text-slate-600">{{ item.bidirectional ? '是' : '否' }}</td>
                <td class="px-3 py-2.5">
                  <span
                    :class="[
                      'px-2 py-0.5 rounded-full text-xs border',
                      item.enabled
                        ? 'bg-emerald-50 text-emerald-700 border-emerald-200'
                        : 'bg-slate-50 text-slate-500 border-slate-200',
                    ]"
                  >
                    {{ item.enabled ? '启用' : '停用' }}
                  </span>
                </td>
                <td class="px-3 py-2.5">
                  <div class="flex justify-end gap-1.5">
                    <button type="button" class="px-2.5 py-1 text-xs border border-slate-200 rounded hover:bg-slate-50" @click="editSynonym(item)">编辑</button>
                    <button type="button" class="px-2.5 py-1 text-xs border border-slate-200 rounded hover:bg-slate-50" @click="toggleSynonym(item)">
                      {{ item.enabled ? '停用' : '启用' }}
                    </button>
                    <button type="button" class="px-2.5 py-1 text-xs border border-red-200 text-red-600 rounded hover:bg-red-50" @click="requestDelete('synonym', item)">删除</button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <Pagination
          v-if="synonymTotal > synonymPageSize"
          v-model:page="synonymPage"
          v-model:size="synonymPageSize"
          :total="synonymTotal"
          :sizes="[20, 50, 100]"
          @change="refreshSynonyms"
        />
      </section>
    </div>
  </div>

  <BaseModal
    :show="Boolean(editDialog)"
    :title="`编辑${editDialog?.type === 'lexicon' ? '词条' : '同义词'}`"
    :subtitle="editDialog?.type === 'lexicon' ? '修改后保存即可，发布索引后生效。' : '修改后保存即可生效。'"
    size="sm"
    :close-disabled="busy"
    @close="closeEditDialog"
  >
    <form id="dict-edit-form" class="p-6 space-y-4" @submit.prevent="submitEdit">
      <label class="block text-sm text-slate-600">
        原词
        <input v-model="editForm.term" class="mt-1 w-full px-3 py-2 border border-slate-200 rounded-lg" required />
      </label>
      <label v-if="editDialog?.type === 'synonym'" class="block text-sm text-slate-600">
        同义词
        <input v-model="editForm.synonym" class="mt-1 w-full px-3 py-2 border border-slate-200 rounded-lg" required />
      </label>
      <div v-if="editDialog?.type === 'lexicon'" class="grid grid-cols-2 gap-3">
        <label class="text-sm text-slate-600">
          词频
          <input v-model="editForm.freq" type="number" min="1" class="mt-1 w-full px-3 py-2 border border-slate-200 rounded-lg" />
        </label>
        <label class="text-sm text-slate-600">
          词性
          <input v-model="editForm.tag" class="mt-1 w-full px-3 py-2 border border-slate-200 rounded-lg" />
        </label>
      </div>
      <label v-else class="block text-sm text-slate-600">
        权重
        <input v-model="editForm.weight" type="number" min="0.01" step="0.01" class="mt-1 w-full px-3 py-2 border border-slate-200 rounded-lg" />
      </label>
      <div class="flex flex-wrap gap-4 text-sm text-slate-600">
        <label><input v-model="editForm.enabled" type="checkbox" class="mr-2" />启用</label>
        <label v-if="editDialog?.type === 'synonym'"><input v-model="editForm.bidirectional" type="checkbox" class="mr-2" />双向</label>
      </div>
    </form>

    <template #footer>
      <div class="dialog-actions">
        <button type="button" class="secondary-button" :disabled="busy" @click="closeEditDialog">取消</button>
        <button type="submit" form="dict-edit-form" class="primary-button" :disabled="busy">保存</button>
      </div>
    </template>
  </BaseModal>
</template>
