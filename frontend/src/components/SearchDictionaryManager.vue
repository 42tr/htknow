<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { api } from '../api'
import { confirmDialog, toast } from '../feedback'
import BaseModal from './BaseModal.vue'
import { ArrowLeftRight, ArrowRight, Check, CheckCheck, ChevronDown, ChevronUp, CloudUpload, Pause, Pencil, Play, Plus, RefreshCw, Search, ToggleLeft, ToggleRight, Trash2, X } from '@lucide/vue'
import IconButton from './IconButton.vue'
import IconLabel from './IconLabel.vue'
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

const synonymQuery = ref('')
const synonymEnabledFilter = ref('all')
const synonyms = ref([])
const synonymTotal = ref(0)
const synonymPage = ref(1)
const synonymPageSize = ref(20)

const isLexicon = computed(() => activeSection.value === 'lexicon')
const entries = computed(() => isLexicon.value ? lexicons.value : synonyms.value)
const selected = computed({
  get: () => isLexicon.value ? selectedLexicons.value : selectedSynonyms.value,
  set: (ids) => {
    if (isLexicon.value) selectedLexicons.value = ids
    else selectedSynonyms.value = ids
  },
})
const filterEntries = async () => {
  try {
    const refresh = isLexicon.value ? refreshLexicons : refreshSynonyms
    await refresh({ resetPage: true })
  } catch (e) {
    error.value = e?.message || '查询失败'
  }
}

const editDialog = ref(null)
const editForm = ref({})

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
  error.value = ''
  try {
    await Promise.all([refreshLexicons(), refreshSynonyms(), refreshStatus()])
  } catch (e) {
    error.value = e?.message || '加载失败'
  } finally {
    loading.value = false
  }
}

const openEditor = (item = null) => {
  error.value = ''
  editDialog.value = { type: activeSection.value, item }
  editForm.value = {
    term: item?.term || '',
    freq: item?.freq ?? '',
    tag: item?.tag || '',
    synonym: item?.synonym || '',
    weight: item?.weight ?? 1,
    bidirectional: item ? Boolean(item.bidirectional) : true,
    enabled: item ? Boolean(item.enabled) : true,
  }
}

const closeEditDialog = () => {
  if (busy.value) return
  editDialog.value = null
  error.value = ''
}

const submitEdit = async () => {
  if (!editDialog.value || busy.value) return
  const { type, item } = editDialog.value
  const form = editForm.value
  const term = form.term.trim()
  if (!term) {
    error.value = type === 'lexicon' ? '词条不能为空' : '原词不能为空'
    return
  }
  error.value = ''
  busy.value = true
  try {
    const payload = { term, enabled: form.enabled }
    if (type === 'lexicon') {
      const tag = form.tag.trim()
      if (item || tag) payload.tag = tag
      if (form.freq !== '') {
        const freq = Number(form.freq)
        if (!Number.isInteger(freq) || freq <= 0) {
          error.value = '词频必须是正整数'
          return
        }
        payload.freq = freq
      }
      if (item) await api.updateLexicon(item.id, payload)
      else await api.createLexicon(payload)
      markLexiconChanged()
    } else {
      const synonym = form.synonym.trim()
      const weight = Number(form.weight)
      if (!synonym) {
        error.value = '同义词不能为空'
        return
      }
      if (!Number.isFinite(weight) || weight <= 0) {
        error.value = '权重必须大于 0'
        return
      }
      Object.assign(payload, { synonym, weight, bidirectional: form.bidirectional })
      if (item) await api.updateSynonym(item.id, payload)
      else await api.createSynonym(payload)
    }
    editDialog.value = null
    toast.success('已保存')
    await (type === 'lexicon' ? refreshLexicons() : refreshSynonyms())
  } catch (e) {
    error.value = e?.message || '保存失败'
  } finally {
    busy.value = false
  }
}

const toggleLexicon = async (item) => {
  if (busy.value) return
  error.value = ''
  busy.value = true
  try {
    await api.toggleLexiconEnabled(item.id, !item.enabled)
    markLexiconChanged()
    await refreshLexicons()
  } catch (e) {
    error.value = e?.message || '更新状态失败'
  } finally {
    busy.value = false
  }
}

const deleteLexicon = async (item) => {
  error.value = ''
  busy.value = true
  try {
    await api.deleteLexicon(item.id)
    toast.success('词条已删除')
    markLexiconChanged()
    await refreshLexicons()
  } catch (e) {
    error.value = e?.message || '删除词条失败'
  } finally {
    busy.value = false
  }
}

const toggleSynonym = async (item) => {
  if (busy.value) return
  error.value = ''
  busy.value = true
  try {
    await api.toggleSynonymEnabled(item.id, !item.enabled)
    await refreshSynonyms()
  } catch (e) {
    error.value = e?.message || '更新状态失败'
  } finally {
    busy.value = false
  }
}

const deleteSynonym = async (item) => {
  error.value = ''
  busy.value = true
  try {
    await api.deleteSynonym(item.id)
    toast.success('同义词已删除')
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

const reportBatch = (action, succeeded, failed) => {
  const summary = `已${action} ${succeeded} 条`
  if (failed) error.value = `${summary}，${failed} 条失败`
  else toast.success(summary)
}

const batchSetEnabled = async (type, enabled) => {
  const ids = type === 'lexicon' ? selectedLexicons.value : selectedSynonyms.value
  if (!ids.length || busy.value) return
  busy.value = true
  batchProgress.value = { done: 0, total: 0, action: enabled ? '启用' : '停用' }
  error.value = ''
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
    reportBatch(enabled ? '启用' : '停用', succeeded, failed)
  } catch (e) {
    error.value = e?.message || '批量操作失败'
  } finally {
    busy.value = false
    batchProgress.value = null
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
  error.value = ''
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
    reportBatch('删除', succeeded, failed)
  } catch (e) {
    error.value = e?.message || '批量删除失败'
  } finally {
    busy.value = false
    batchProgress.value = null
  }
}

const publishLexicon = async () => {
  if (publishLoading.value) return
  error.value = ''
  publishLoading.value = true
  try {
    const resp = await api.publishLexicon()
    toast.success(`已启动重建任务 #${resp.job_id}`)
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
    <header class="dict-status-banner" :class="{ 'has-pending': pendingChanges > 0 }">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="flex flex-wrap items-center gap-2.5">
          <h1 class="text-lg font-semibold">检索词典</h1>
          <span v-if="rebuildStatus.status !== 'idle'" title="索引状态" :class="['inline-flex px-2.5 py-0.5 rounded-full border text-xs', statusBadgeClass]">
            {{ rebuildLabel }}
          </span>
          <span v-if="pendingChanges" class="pending-changes tabular-nums">{{ pendingChanges }} 项待发布</span>
        </div>
        <div class="flex items-center gap-2">
          <IconButton
            v-if="!isRebuilding"
            :icon="showRebuildDetails ? ChevronUp : ChevronDown"
            :label="showRebuildDetails ? '收起详情' : '任务详情'"
            :aria-expanded="showRebuildDetails"
            @click="showRebuildDetails = !showRebuildDetails"
          />
          <IconButton
            :icon="RefreshCw"
            label="刷新"
            :busy="loading || statusLoading"
            :disabled="loading || statusLoading || busy || publishLoading"
            @click="refreshAll"
          />
          <IconButton
            :icon="CloudUpload"
            class="primary-button"
            label="发布并重建索引"
            :busy="publishLoading"
            :disabled="busy || publishLoading || isRebuilding || !pendingChanges"
            @click="publishLexicon"
          />
        </div>
      </div>

      <div v-if="isRebuilding || showRebuildDetails" class="pt-2.5 border-t border-slate-200/70 space-y-2.5">
        <div>
          <div class="flex justify-between text-xs text-slate-500 mb-1 tabular-nums">
            <span>{{ rebuildStatus.phase || '-' }} · {{ progressText }}</span>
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

      <p v-if="rebuildStatus.error" class="text-sm text-red-600 bg-red-50 border border-red-100 rounded-lg p-2.5 m-0">
        {{ rebuildStatus.error }}
      </p>
      <p v-if="error && !editDialog" role="alert" class="text-sm text-red-700 bg-red-50 border border-red-100 rounded-lg p-2.5 m-0">
        {{ error }}
      </p>
    </header>

    <div class="dictionary-body bg-white rounded-2xl border border-slate-200 overflow-hidden">
      <div class="view-tabs dict-tabs px-6" role="tablist" aria-label="词典模块切换">
        <button
          type="button"
          role="tab"
          :aria-selected="activeSection === 'lexicon'"
          :class="{ active: activeSection === 'lexicon' }"
          @click="activeSection = 'lexicon'"
        >
          词表 <span class="text-xs opacity-70 tabular-nums">({{ lexiconTotal }})</span>
        </button>
        <button
          type="button"
          role="tab"
          :aria-selected="activeSection === 'synonym'"
          :class="{ active: activeSection === 'synonym' }"
          @click="activeSection = 'synonym'"
        >
          同义词 <span class="text-xs opacity-70 tabular-nums">({{ synonymTotal }})</span>
        </button>
      </div>

      <section class="p-6 space-y-4">
        <form class="dict-tools" @submit.prevent="filterEntries">
          <input v-if="isLexicon" v-model="lexiconQuery" aria-label="搜索词条" type="search" placeholder="搜索词条" />
          <input v-else v-model="synonymQuery" aria-label="搜索原词或同义词" type="search" placeholder="原词或同义词" />
          <select v-if="isLexicon" v-model="lexiconEnabledFilter" aria-label="按启用状态筛选词表">
            <option value="all">全部状态</option>
            <option value="enabled">启用</option>
            <option value="disabled">停用</option>
          </select>
          <select v-else v-model="synonymEnabledFilter" aria-label="按启用状态筛选同义词">
            <option value="all">全部状态</option>
            <option value="enabled">启用</option>
            <option value="disabled">停用</option>
          </select>
          <IconButton type="submit" :icon="Search" label="筛选" class="secondary-button" />
          <IconButton
            :icon="Plus"
            class="primary-button ml-auto"
            :label="isLexicon ? '新增词条' : '新增同义词'"
            :disabled="busy"
            @click="openEditor()"
          />
        </form>

        <div v-if="selected.length" class="batch-toolbar">
          <IconLabel :icon="CheckCheck" label="已选择">{{ selected.length }}</IconLabel>
          <span v-if="batchProgress" class="tabular-nums">{{ batchProgress.action }} {{ batchProgress.done }} / {{ batchProgress.total }}</span>
          <IconButton :icon="Play" label="批量启用" :disabled="busy" @click="batchSetEnabled(activeSection, true)" />
          <IconButton :icon="Pause" label="批量停用" :disabled="busy" @click="batchSetEnabled(activeSection, false)" />
          <IconButton :icon="Trash2" class="danger" label="批量删除" :disabled="busy" @click="requestBatchDelete(activeSection)" />
          <IconButton :icon="X" label="取消选择" :disabled="busy" @click="selected = []" />
        </div>

        <div class="dictionary-table border border-slate-200 rounded-xl overflow-auto">
          <table class="w-full text-sm text-left">
            <thead class="bg-slate-50 text-slate-500">
              <tr>
                <th class="w-10">
                  <input
                    type="checkbox"
                    :aria-label="isLexicon ? '选择全部词条' : '选择全部同义词'"
                    :checked="entries.length > 0 && selected.length === entries.length"
                    :indeterminate="selected.length > 0 && selected.length < entries.length"
                    @change="selected = $event.target.checked ? entries.map((item) => item.id) : []"
                  />
                </th>
                <th>{{ isLexicon ? '词条' : '原词' }}</th>
                <th>{{ isLexicon ? '词频' : '同义词' }}</th>
                <th>{{ isLexicon ? '词性' : '权重' }}</th>
                <th v-if="!isLexicon">方向</th>
                <th>启用</th>
                <th class="text-right">操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="!entries.length">
                <td :colspan="isLexicon ? 6 : 7" class="text-center text-slate-400">{{ isLexicon ? '暂无词条' : '暂无同义词' }}</td>
              </tr>
              <tr v-for="item in entries" :key="item.id" class="border-t border-slate-100 hover:bg-slate-50/60">
                <td>
                  <input v-model="selected" type="checkbox" :value="item.id" :aria-label="`选择${isLexicon ? '词条' : '同义词'} ${item.term}`" />
                </td>
                <td class="text-slate-800 font-medium break-all">{{ item.term }}</td>
                <td class="dict-meta text-slate-600 break-all tabular-nums" :data-label="isLexicon ? '词频' : '同义词'">{{ isLexicon ? (item.freq ?? '–') : item.synonym }}</td>
                <td class="dict-meta text-slate-600 break-all" :data-label="isLexicon ? '词性' : '权重'">{{ isLexicon ? (item.tag || '–') : item.weight }}</td>
                <td v-if="!isLexicon" class="dict-meta">
                  <IconLabel :icon="item.bidirectional ? ArrowLeftRight : ArrowRight" :label="item.bidirectional ? '双向' : '单向'" />
                </td>
                <td>
                  <IconButton
                    :icon="item.enabled ? ToggleRight : ToggleLeft"
                    class="dict-switch"
                    role="switch"
                    :label="`启用 ${item.term}`"
                    :title="item.enabled ? '停用' : '启用'"
                    :aria-checked="item.enabled"
                    :disabled="busy"
                    @click="isLexicon ? toggleLexicon(item) : toggleSynonym(item)"
                  />
                </td>
                <td>
                  <div class="flex justify-end gap-1">
                    <IconButton :icon="Pencil" class="compact" :label="`编辑 ${item.term}`" :disabled="busy" @click="openEditor(item)" />
                    <IconButton :icon="Trash2" class="compact danger" :label="`删除 ${item.term}`" :disabled="busy" @click="requestDelete(activeSection, item)" />
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <Pagination
          v-if="isLexicon"
          v-model:page="lexiconPage"
          v-model:size="lexiconPageSize"
          :total="lexiconTotal"
          :sizes="[20, 50, 100]"
          @change="refreshLexicons"
        />
        <Pagination
          v-else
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
    :title="`${editDialog?.item ? '编辑' : '新增'}${editDialog?.type === 'lexicon' ? '词条' : '同义词'}`"
    size="sm"
    :close-disabled="busy"
    @close="closeEditDialog"
  >
    <form id="dict-edit-form" class="p-6 space-y-4" @submit.prevent="submitEdit">
      <label class="block text-sm text-slate-600">
        {{ editDialog?.type === 'lexicon' ? '词条' : '原词' }}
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
      <p v-if="error" role="alert" class="inline-error">{{ error }}</p>
    </form>

    <template #footer>
      <div class="dialog-actions">
        <IconButton :icon="Check" label="保存" type="submit" form="dict-edit-form" class="primary-button" :busy="busy" :disabled="busy" />
      </div>
    </template>
  </BaseModal>
</template>
