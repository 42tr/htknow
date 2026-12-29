<script setup>
import { ref, onMounted, onBeforeUnmount, computed, nextTick, watch } from 'vue'
import { api } from '../api'
import { vDialog, vMenu } from '../dialog'
import { confirmDialog, toast } from '../feedback'
import { ensureSliceTypes, setCurrentKb } from '../store'
import LibraryWave from './LibraryWave.vue'
import KnowledgeDirectory from './KnowledgeDirectory.vue'
import FileCard from './FileCard.vue'
import FileDetail from './FileDetail.vue'
import FileSlices from './FileSlices.vue'
import FileTagsModal from './FileTagsModal.vue'
import FileSliceSettingsModal from './FileSliceSettingsModal.vue'
import ArchiveViewer from './ArchiveViewer.vue'
import KnowledgeBaseSelector from './KnowledgeBaseSelector.vue'
import CreateKnowledgeBase from './CreateKnowledgeBase.vue'
import FileStatusSummary from './FileStatusSummary.vue'
import KnowledgeBaseExportModal from './KnowledgeBaseExportModal.vue'
import KbPermissionModal from './KbPermissionModal.vue'
import ResourceIcon from './ResourceIcon.vue'
import KnowledgeGraph from './KnowledgeGraph.vue'
import WikiBrowser from './WikiBrowser.vue'

const props = defineProps({
  initialKbId: {
    type: Number,
    default: null,
  },
})

const emit = defineEmits(['upload', 'kb-change'])
const directoryOpen = ref(false)
const directoryVersion = ref(0)
const showStats = ref(false)
const currentKb = ref(null)
const childrenKbs = ref([])
const files = ref([])
const breadcrumbs = ref([])
const loading = ref(true)
const error = ref('')
const reparseFailedLoading = ref(false)
const childKbReparseLoading = ref({})
const createKnowledgeBase = ref(null)
const createParentId = ref(null)
const priorityDrafts = ref({})
const prioritySaving = ref({})
const locatedFileId = ref(null)
const listSentinel = ref(null)
const loadingMore = ref(false)
let listObserver = null

// Multi-select batch actions for files
const selectedFileIds = ref([])
const batchBusy = ref(false)
const batchMoveOpen = ref(false)

const allVisibleSelected = computed(
  () => files.value.length > 0 && selectedFileIds.value.length === files.value.length,
)

const toggleFileSelection = (fileId) => {
  const index = selectedFileIds.value.indexOf(fileId)
  if (index === -1) selectedFileIds.value.push(fileId)
  else selectedFileIds.value.splice(index, 1)
}

const toggleSelectAllFiles = (checked) => {
  selectedFileIds.value = checked ? files.value.map((f) => f.id) : []
}

// Single-instance file modals lifted from FileCard rows
const activeFileDetail = ref(null)
const activeFileSlices = ref(null)
const activeFileTags = ref(null)
const activeFileSettings = ref(null)
const activeFileMove = ref(null)
const activeFileGraph = ref(null)
const activeFileArchive = ref(null)
const movingFile = ref(false)

// Pagination / filter state for KB file list
const currentPage = ref(1)
const pageSize = ref(10)
const totalFiles = ref(0)
const fileFilterName = ref('')
const filtering = ref(false)
let navigationRequest = 0
const fileFilterTag = ref('')

// Pagination state for the KB grid
const kbCurrentPage = ref(1)
const kbPageSize = ref(12)
const totalKbs = ref(0)

const hasMoreKbs = computed(() => childrenKbs.value.length < totalKbs.value)
const hasMoreFiles = computed(() => files.value.length < totalFiles.value)
const hasMoreContent = computed(() => hasMoreKbs.value || hasMoreFiles.value)

// Permission modal state
const showPermissionModal = ref(false)
const permissionModalKb = ref(null)

const openPermissionModal = (kb) => {
  permissionModalKb.value = kb
  showPermissionModal.value = true
}

// Knowledge graph dialog state
const graphScope = ref(null)

const openWorkspaceGraph = () => {
  const kbId = currentKb.value?.id ?? null
  graphScope.value = {
    kbId,
    title: kbId ? '知识库知识图谱' : '全局知识图谱',
    subtitle: kbId ? currentKb.value.name : '所有知识库的实体与关系',
  }
}

const openKbGraph = (kb) => {
  graphScope.value = {
    kbId: kb.id,
    title: '知识库知识图谱',
    subtitle: kb.name,
  }
}

// Wiki dialog state
const wikiScope = ref(null)

const canEditKb = (kb) => {
  const permission = kb?.current_user_permission
  if (!permission) return true
  return permission === 'admin' || permission === 'editor'
}

const openWorkspaceWiki = () => {
  const kb = currentKb.value
  if (!kb?.id) {
    toast.info('请先进入一个知识库再查看 Wiki')
    return
  }
  wikiScope.value = {
    kbId: kb.id,
    title: '知识库 Wiki',
    subtitle: kb.name,
    canEdit: canEditKb(kb),
  }
}

const openKbWiki = (kb) => {
  wikiScope.value = {
    kbId: kb.id,
    title: '知识库 Wiki',
    subtitle: kb.name,
    canEdit: canEditKb(kb),
  }
}

// Export state
const exportRecords = ref([])
const showExportModal = ref(false)
const EXPORT_RECORDS_KEY = 'htknow_export_records'

const loadExportRecords = () => {
  try {
    const raw = localStorage.getItem(EXPORT_RECORDS_KEY)
    if (raw) exportRecords.value = JSON.parse(raw)
  } catch {
    exportRecords.value = []
  }
}

const saveExportRecords = () => {
  localStorage.setItem(EXPORT_RECORDS_KEY, JSON.stringify(exportRecords.value))
}

const addExportRecord = (result) => {
  const manifest = result.manifest || {}
  const record = {
    id: Date.now(),
    timestamp: new Date().toISOString(),
    exportId: result.export_id || '',
    downloadUrl: result.download_url || '',
    kbNames: manifest.kb_names || [],
    kbCount: manifest.kb_ids?.length || 0,
    kb_ids: manifest.kb_ids || [],
    fileCount: manifest.file_count || 0,
    sliceCount: manifest.slice_count || 0,
    tantivyDocCount: manifest.tantivy_doc_count || 0,
    lancedbRowCount: manifest.lancedb_row_count || 0,
  }
  exportRecords.value.unshift(record)
  if (exportRecords.value.length > 50) {
    exportRecords.value = exportRecords.value.slice(0, 50)
  }
  saveExportRecords()
  toast.success('知识库导出完成，可在下方导出记录下载')
}

const clearExportRecords = () => {
  exportRecords.value = []
  localStorage.removeItem(EXPORT_RECORDS_KEY)
  toast.info('已清空导出记录')
}

const createEmptyStats = () => ({
  total: 0,
  pending: 0,
  processing: 0,
  completed: 0,
  skipped: 0,
  failed: 0,
  unknown: 0,
  processing_files: [],
  failed_files: [],
})
const stats = ref(createEmptyStats())
const statsLoading = ref(true)
const statsError = ref('')

const statusSegments = computed(() => {
  const total = stats.value.total || 0
  if (!total) return []
  return [
    { key: 'completed', cls: 'status-seg-completed', pct: (stats.value.completed / total) * 100 },
    { key: 'processing', cls: 'status-seg-processing', pct: (stats.value.processing / total) * 100 },
    { key: 'pending', cls: 'status-seg-pending', pct: (stats.value.pending / total) * 100 },
    { key: 'failed', cls: 'status-seg-failed', pct: (stats.value.failed / total) * 100 },
    { key: 'skipped', cls: 'status-seg-skipped', pct: (stats.value.skipped / total) * 100 },
  ].filter((seg) => seg.pct > 0)
})

const statsSubtitle = computed(() => {
  if (currentKb.value && currentKb.value.id !== null) {
    return `覆盖 ${currentKb.value.name} 及其子知识库`
  }
  return '覆盖所有知识库（含待归类文件）'
})

const getCurrentKbId = () => currentKb.value?.id ?? null

const fetchStats = async (kbId) => {
  statsLoading.value = true
  statsError.value = ''
  try {
    const params = {}
    if (kbId !== null && kbId !== undefined) {
      params.kbId = kbId
      params.includeDescendants = true
    }
    stats.value = await api.getFileStats(params)
  } catch (e) {
    statsError.value = e?.message || '加载统计失败'
  } finally {
    statsLoading.value = false
  }
}

const loadKbContent = async (kbId, { emitRoute = true } = {}) => {
  const request = ++navigationRequest
  const targetId = kbId ?? null
  currentPage.value = 1
  kbCurrentPage.value = 1
  selectedFileIds.value = []
  loading.value = true
  error.value = ''
  try {
    let newCurrentKb
    if (targetId === null) {
      const [kbData, unassignedFiles] = await Promise.all([
        api.getKnowledgeBases(null, {
          page: kbCurrentPage.value,
          size: kbPageSize.value,
        }),
        api.getFiles(null, null, {
          page: currentPage.value,
          size: pageSize.value,
        }),
      ])
      if (request !== navigationRequest) return
      childrenKbs.value = kbData.items || []
      totalKbs.value = kbData.total || 0
      files.value = unassignedFiles.items || []
      totalFiles.value = unassignedFiles.total || 0
      newCurrentKb = { id: null, name: '所有知识库', kb_type: null }
      breadcrumbs.value = []
    } else {
      const [data, kbData, filesData] = await Promise.all([
        api.getKnowledgeBase(targetId),
        api.getKnowledgeBases(targetId, {
          page: kbCurrentPage.value,
          size: kbPageSize.value,
        }),
        api.getKnowledgeBaseFiles(targetId, {
          page: currentPage.value,
          size: pageSize.value,
          filename: fileFilterName.value || undefined,
          tag: fileFilterTag.value || undefined,
        }),
      ])
      if (request !== navigationRequest) return
      childrenKbs.value = kbData.items || []
      totalKbs.value = kbData.total || 0
      files.value = filesData.items || []
      totalFiles.value = filesData.total || 0
      newCurrentKb = {
        id: data.id,
        name: data.name,
        description: data.description,
        kb_type: data.kb_type,
        current_user_permission: data.current_user_permission,
      }
      breadcrumbs.value = data.path || []
    }
    const nextPriorityDrafts = {}
    for (const kb of childrenKbs.value) {
      nextPriorityDrafts[kb.id] = Number.isInteger(kb.parse_priority)
        ? kb.parse_priority
        : 50
    }
    priorityDrafts.value = nextPriorityDrafts
    currentKb.value = newCurrentKb
    setCurrentKb(newCurrentKb)
    if (emitRoute) emit('kb-change', targetId)
    await fetchStats(targetId)
  } catch (e) {
    if (request === navigationRequest) error.value = e.message
  } finally {
    if (request === navigationRequest) loading.value = false
  }
}

const loadMoreContent = async () => {
  if (loading.value || loadingMore.value || !hasMoreContent.value) return
  loadingMore.value = true
  const request = navigationRequest
  try {
    const targetId = getCurrentKbId()
    if (hasMoreKbs.value) {
      const nextPage = kbCurrentPage.value + 1
      const data = await api.getKnowledgeBases(targetId, {
        page: nextPage,
        size: kbPageSize.value,
      })
      if (request !== navigationRequest) return
      const nextItems = data.items || []
      if (!nextItems.length) totalKbs.value = childrenKbs.value.length
      childrenKbs.value.push(...nextItems)
      kbCurrentPage.value = nextPage
      for (const kb of nextItems) {
        priorityDrafts.value[kb.id] = Number.isInteger(kb.parse_priority)
          ? kb.parse_priority
          : 50
      }
      return
    }

    const nextPage = currentPage.value + 1
    const data =
      targetId === null
        ? await api.getFiles(null, null, {
            page: nextPage,
            size: pageSize.value,
          })
        : await api.getKnowledgeBaseFiles(targetId, {
            page: nextPage,
            size: pageSize.value,
            filename: fileFilterName.value || undefined,
            tag: fileFilterTag.value || undefined,
          })
    if (request !== navigationRequest) return
    if (!data.items?.length) totalFiles.value = files.value.length
    files.value.push(...(data.items || []))
    currentPage.value = nextPage
  } catch (err) {
    error.value = err?.message || '加载更多内容失败'
  } finally {
    loadingMore.value = false
  }
}

// --- Navigation ---
const navigateToKb = (kbId, options) => {
  directoryOpen.value = false
  filtering.value = false
  currentPage.value = 1
  kbCurrentPage.value = 1
  fileFilterName.value = ''
  fileFilterTag.value = ''
  return loadKbContent(kbId, options)
}

watch(
  () => props.initialKbId,
  (nextId) => {
    const currentId = getCurrentKbId()
    if (nextId !== currentId) {
      navigateToKb(nextId ?? null, { emitRoute: false })
    }
  },
)

const scrollBehavior = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth'

const openUnassigned = async () => {
  await navigateToKb(null)
  await nextTick()
  document
    .querySelector('.file-section')
    ?.scrollIntoView({ behavior: scrollBehavior() })
}

const applyFileFilters = () => {
  filtering.value = Boolean(fileFilterName.value || fileFilterTag.value)
  currentPage.value = 1
  loadKbContent(getCurrentKbId(), { emitRoute: false })
}

const handleLocateFile = async (file) => {
  if (!file?.id) return

  locatedFileId.value = null
  currentPage.value = 1
  fileFilterName.value = ''
  fileFilterTag.value = ''
  await loadKbContent(file.kb_id ?? null)
  while (
    !files.value.some((item) => item.id === file.id) &&
    hasMoreContent.value &&
    !error.value
  ) {
    await loadMoreContent()
  }
  await nextTick()

  const target = document.getElementById(`file-card-${file.id}`)
  if (!target) {
    toast.warning('文件所在知识库已打开，但未找到该文件，可能已被移动或删除')
    return
  }

  locatedFileId.value = file.id
  target.scrollIntoView({ behavior: scrollBehavior(), block: 'center' })
  window.setTimeout(() => {
    if (locatedFileId.value === file.id) locatedFileId.value = null
  }, 3000)
}

// --- Event Handlers ---
const closeKbMenu = (event) => {
  event?.currentTarget?.closest('details')?.removeAttribute('open')
}

const dismissKbMenu = (event) => {
  closeKbMenu(event)
  event.currentTarget.querySelector('summary')?.focus()
}

const handleKbCreated = () => {
  directoryVersion.value++
  loadKbContent(getCurrentKbId(), { emitRoute: false })
}

const openCreateKnowledgeBase = async (kb) => {
  createParentId.value = kb?.id ?? null
  await nextTick()
  createKnowledgeBase.value?.open()
}

const handleDeleteKb = async (e, kb) => {
  e.stopPropagation()
  closeKbMenu(e)
  const confirmed = await confirmDialog({
    title: '删除知识库',
    message: `确定要删除知识库「${kb.name}」及其所有内容吗？此操作不可逆。`,
    confirmText: '删除',
    danger: true,
  })
  if (!confirmed) return

  try {
    await api.deleteKnowledgeBase(kb.id)
    toast.success(`已删除知识库「${kb.name}」`)
    directoryVersion.value++
    await loadKbContent(getCurrentKbId(), { emitRoute: false })
  } catch (err) {
    toast.error('删除失败：' + err.message)
  }
}

const handleFileAction = () => {
  loadKbContent(getCurrentKbId(), { emitRoute: false })
}

const handleBatchDeleteFiles = async () => {
  const ids = [...selectedFileIds.value]
  if (!ids.length || batchBusy.value) return
  const confirmed = await confirmDialog({
    title: '批量删除文件',
    message: `确定要删除选中的 ${ids.length} 个文件吗？此操作不可撤销。`,
    confirmText: '批量删除',
    danger: true,
  })
  if (!confirmed) return

  batchBusy.value = true
  try {
    const result = await api.batchDeleteFiles(ids)
    const deletedCount = result?.deleted?.length ?? result?.deleted_count ?? ids.length
    const failedCount = result?.failed?.length ?? 0
    toast.success(
      failedCount > 0
        ? `已删除 ${deletedCount} 个文件，${failedCount} 个失败`
        : `已删除 ${deletedCount} 个文件`,
    )
    selectedFileIds.value = []
    await loadKbContent(getCurrentKbId(), { emitRoute: false })
  } catch (err) {
    toast.error('批量删除失败：' + (err?.message || '未知错误'))
  } finally {
    batchBusy.value = false
  }
}

const handleBatchMoveToKb = async (targetKb) => {
  const ids = [...selectedFileIds.value]
  if (!ids.length || batchBusy.value) return
  const targetKbId = targetKb?.id ?? null
  const targetName = targetKb?.name || '未分配知识库'
  const movable = files.value.filter(
    (f) => ids.includes(f.id) && f.status !== 2 && (f.kb_id ?? null) !== targetKbId,
  )
  if (!movable.length) {
    toast.info('所选文件均已在目标知识库中或正在处理中')
    return
  }

  const confirmed = await confirmDialog({
    title: '批量移动文件',
    message: `确定要将 ${movable.length} 个文件移动到「${targetName}」吗？移动后会重新进入解析流程。`,
    confirmText: '确认移动',
  })
  if (!confirmed) return

  batchBusy.value = true
  try {
    const outcomes = await Promise.allSettled(
      movable.map((f) => api.moveFile(f.id, targetKbId)),
    )
    const failed = outcomes.filter((r) => r.status === 'rejected').length
    const succeeded = movable.length - failed
    toast.success(
      failed > 0
        ? `已移动 ${succeeded} 个文件，${failed} 个失败`
        : `已将 ${succeeded} 个文件移至「${targetName}」`,
    )
    selectedFileIds.value = []
    await loadKbContent(getCurrentKbId(), { emitRoute: false })
  } catch (err) {
    toast.error('批量移动失败：' + (err?.message || '未知错误'))
  } finally {
    batchBusy.value = false
  }
}

const handleMoveFileToKb = async (targetKb) => {
  const file = activeFileMove.value
  if (!file || movingFile.value) return
  const targetKbId = targetKb?.id ?? null
  const currentKbId = file.kb_id ?? null
  if (targetKbId === currentKbId) {
    toast.info('文件已在当前知识库中')
    return
  }

  const targetName = targetKb?.name || '未分配知识库'
  const confirmed = await confirmDialog({
    title: '移动文件',
    message: `确定要将「${file.filename}」移动到「${targetName}」吗？移动后会重新进入解析流程。`,
    confirmText: '移动',
  })
  if (!confirmed) return

  movingFile.value = true
  try {
    await api.moveFile(file.id, targetKbId)
    toast.success(`已移动至「${targetName}」`)
    activeFileMove.value = null
    handleFileAction()
  } catch (err) {
    toast.error('移动失败：' + err.message)
  } finally {
    movingFile.value = false
  }
}

const handleTogglePublic = async (e, kb) => {
  e.stopPropagation()
  closeKbMenu(e)
  const newPublic = !kb.is_public
  const confirmed = await confirmDialog({
    title: '修改知识库可见性',
    message: `确定要将知识库「${kb.name}」设置为${newPublic ? '公开' : '私有'}吗？`,
    confirmText: '确认',
  })
  if (!confirmed) return

  try {
    await api.updateKnowledgeBase(kb.id, { is_public: newPublic })
    toast.success(`已将「${kb.name}」设为${newPublic ? '公开' : '私有'}`)
    await loadKbContent(getCurrentKbId(), { emitRoute: false })
  } catch (err) {
    toast.error('更新失败：' + err.message)
  }
}

const handleReparseFailedFiles = async () => {
  const failedCount = stats.value?.failed ?? 0
  if (failedCount <= 0) {
    toast.info('当前范围内没有处理失败的文件')
    return
  }

  const isRootScope = !currentKb.value || currentKb.value.id === null
  const scopeLabel = isRootScope
    ? '所有知识库及待归类文件中的失败文件'
    : `「${currentKb.value.name || '当前知识库'}」及其子知识库中的失败文件`

  const confirmed = await confirmDialog({
    title: '重试失败文件',
    message: `确定要重试${scopeLabel}吗？原文解析成功的文件只重试 Wiki。`,
    confirmText: '开始重试',
  })
  if (!confirmed) return

  reparseFailedLoading.value = true
  try {
    const result = isRootScope
      ? await api.reparseFailedFiles()
      : await api.reparseFailedFiles({
          kbId: currentKb.value.id,
          includeDescendants: true,
        })
    const count = result?.file_count ?? 0
    toast.success(
      count > 0
        ? `已提交 ${count} 个失败文件重试`
        : '当前范围内没有可重试的失败文件',
    )
    await loadKbContent(getCurrentKbId(), { emitRoute: false })
  } catch (err) {
    toast.error('重试失败文件失败：' + err.message)
  } finally {
    reparseFailedLoading.value = false
  }
}

const handleReparseChildKb = async (e, kb) => {
  e?.stopPropagation?.()
  closeKbMenu(e)
  if (!kb || kb.kb_type === 'storage') {
    toast.info('存储型知识库不参与解析')
    return
  }
  if (childKbReparseLoading.value[kb.id]) return
  const confirmed = await confirmDialog({
    title: '重新解析知识库',
    message: `确定要重新解析「${kb.name}」及其子知识库吗？`,
    confirmText: '重新解析',
  })
  if (!confirmed) return

  childKbReparseLoading.value[kb.id] = true
  try {
    const result = await api.reparseKnowledgeBase(kb.id)
    const kbCount = result?.kb_count ?? 0
    const fileCount = result?.file_count ?? 0
    toast.success(
      `已提交「${kb.name}」重新解析（覆盖 ${kbCount} 个知识库、${fileCount} 个文件）`,
    )
    await loadKbContent(getCurrentKbId(), { emitRoute: false })
  } catch (err) {
    toast.error('重新解析失败：' + err.message)
  } finally {
    childKbReparseLoading.value[kb.id] = false
  }
}

const handleSaveParsePriority = async (e, kb) => {
  e.stopPropagation()
  if (!kb || kb.kb_type === 'storage') return

  const raw = priorityDrafts.value[kb.id]
  const value = Number(raw)
  if (!Number.isInteger(value) || value < 0 || value > 100) {
    toast.warning('解析优先级必须是 0 到 100 的整数')
    priorityDrafts.value[kb.id] = Number.isInteger(kb.parse_priority)
      ? kb.parse_priority
      : 50
    return
  }
  if (value === kb.parse_priority) return

  prioritySaving.value[kb.id] = true
  try {
    await api.updateKnowledgeBase(kb.id, { parse_priority: value })
    kb.parse_priority = value
    toast.success(`已更新「${kb.name}」解析优先级为 ${value}`)
  } catch (err) {
    toast.error('保存优先级失败：' + (err?.message || '未知错误'))
    priorityDrafts.value[kb.id] = Number.isInteger(kb.parse_priority)
      ? kb.parse_priority
      : 50
  } finally {
    prioritySaving.value[kb.id] = false
  }
}

defineExpose({
  refresh: () => loadKbContent(getCurrentKbId(), { emitRoute: false }),
})

// Initial load & status polling
let statusTimer = null
let refreshingStatus = false
const refreshProcessingStatus = async () => {
  if (document.hidden || loading.value || loadingMore.value || refreshingStatus) return
  if (!stats.value.pending && !stats.value.processing) return
  const request = navigationRequest
  const kbId = getCurrentKbId()
  const pageCount = currentPage.value
  refreshingStatus = true
  try {
    const pages = Array.from({ length: pageCount }, (_, i) => {
      const params = {
        page: i + 1,
        size: pageSize.value,
        filename: fileFilterName.value || undefined,
        tag: fileFilterTag.value || undefined,
      }
      return kbId === null
        ? api.getFiles(null, null, params)
        : api.getKnowledgeBaseFiles(kbId, params)
    })
    const [nextStats, ...results] = await Promise.all([
      api.getFileStats(kbId === null ? {} : { kbId, includeDescendants: true }),
      ...pages,
    ])
    if (request !== navigationRequest || pageCount !== currentPage.value) return
    const updates = new Map(
      results.flatMap((result) => result.items || []).map((file) => [file.id, file]),
    )
    for (const file of files.value) {
      if (updates.has(file.id)) Object.assign(file, updates.get(file.id))
    }
    stats.value = nextStats
  } catch {
    // 临时网络错误留给下一轮重试
  } finally {
    refreshingStatus = false
  }
}

onMounted(async () => {
  statusTimer = window.setInterval(refreshProcessingStatus, 5000)
  ensureSliceTypes().catch(() => {})
  await loadKbContent(props.initialKbId ?? null, { emitRoute: false })
  loadExportRecords()
  listObserver = new IntersectionObserver(
    (entries) => {
      if (entries.some((entry) => entry.isIntersecting)) loadMoreContent()
    },
    { rootMargin: '240px 0px' },
  )
  await nextTick()
  if (listSentinel.value) listObserver.observe(listSentinel.value)
})

watch(listSentinel, (el, old) => {
  if (old) listObserver?.unobserve(old)
  if (el) listObserver?.observe(el)
})
onBeforeUnmount(() => {
  navigationRequest += 1
  window.clearInterval(statusTimer)
  listObserver?.disconnect()
})
</script>

<template>
  <div class="library-layout">
    <button type="button" class="directory-toggle" aria-controls="library-directory"
      :aria-expanded="directoryOpen" @click="directoryOpen = !directoryOpen">
      <ResourceIcon type="library" class="directory-root-icon" />
      资料目录
      <span>{{ directoryOpen ? '收起 −' : '展开 ＋' }}</span>
    </button>
    <aside id="library-directory" class="directory-panel" :class="{ expanded: directoryOpen }">
      <div class="directory-heading">资料目录</div>
      <div class="directory-root-row" :class="{ active: currentKb?.id == null }">
        <button type="button" class="directory-root" @click="navigateToKb(null)">
          <ResourceIcon type="library" class="directory-root-icon" />
          <span>全部知识库</span>
        </button>
        <button
          type="button"
          class="directory-export"
          aria-label="导出知识库"
          title="导出知识库"
          @click="showExportModal = true"
        >
          <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M12 3v12m0 0 4-4m-4 4-4-4" />
            <path d="M5 17v3h14v-3" />
          </svg>
        </button>
      </div>
      <KnowledgeDirectory
        :key="directoryVersion"
        :selected-id="currentKb?.id"
        @select="navigateToKb"
        @create="openCreateKnowledgeBase"
        @reparse="(kb) => handleReparseChildKb(null, kb)"
        @graph="openKbGraph"
        @wiki="openKbWiki"
      />
      <button type="button" class="directory-root" @click="openUnassigned">
        <ResourceIcon type="file" class="directory-root-icon" />
        待归类文件
      </button>
      <CreateKnowledgeBase
        ref="createKnowledgeBase"
        :parent-id="createParentId"
        hide-trigger
        @created="handleKbCreated"
      />
    </aside>

    <div class="knowledge-workspace space-y-5">
      <div class="workspace-toolbar">
        <LibraryWave />
        <div class="workspace-toolbar-summary">
          <nav
            v-if="currentKb?.id != null"
            class="kb-breadcrumbs"
            aria-label="知识库路径"
          >
            <button type="button" @click="navigateToKb(null)">全部知识库</button>
            <template v-for="crumb in breadcrumbs" :key="crumb.id">
              <span class="kb-crumb-sep" aria-hidden="true">/</span>
              <button type="button" @click="navigateToKb(crumb.id)">
                {{ crumb.name }}
              </button>
            </template>
            <span class="kb-crumb-sep" aria-hidden="true">/</span>
            <span class="kb-crumb-current" aria-current="page">{{ currentKb.name }}</span>
          </nav>
          <div v-else class="library-caption">
            <ResourceIcon type="library" class="directory-root-icon" /> 知识空间
          </div>
          <h1>
            {{ currentKb?.id ? currentKb.name : '全部知识库' }}
          </h1>
          <p class="tabular-nums">
            {{ totalKbs }} 个{{ currentKb?.id ? '子知识库' : '知识库' }} · {{ totalFiles }} 个{{ currentKb?.id ? '文件' : '待归类文件' }}
            <span v-if="currentKb?.description" class="library-description">{{ currentKb.description }}</span>
          </p>
        </div>
        <div class="workspace-toolbar-actions flex-wrap">
          <button
            v-if="currentKb?.id"
            type="button"
            class="secondary-button"
            @click="openWorkspaceWiki"
          >
            知识库 Wiki
          </button>
          <button type="button" class="secondary-button" @click="openWorkspaceGraph">
            <svg width="16" height="16" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
              <circle cx="5" cy="12" r="3"/><circle cx="18" cy="5" r="3"/><circle cx="18" cy="19" r="3"/>
              <path d="m8 11 7-5m-7 7 7 5M18 8v8"/>
            </svg>
            知识图谱
          </button>
          <button
            type="button"
            class="primary-button"
            @click="openCreateKnowledgeBase(currentKb?.id ? currentKb : null)"
          >
            ＋ 新建知识库
          </button>
        </div>
      </div>

      <!-- Status strip with stacked progress bar -->
      <div class="status-strip-wrap">
        <button
          type="button"
          class="status-strip tabular-nums"
          :aria-expanded="showStats"
          @click="showStats = !showStats"
        >
          <strong>文件状态</strong>
          <span><i class="status-seg-completed"></i>已完成 <b>{{ stats.completed }}</b></span>
          <span><i class="status-seg-processing"></i>处理中 <b>{{ stats.processing }}</b></span>
          <span v-if="stats.pending"><i class="status-seg-pending"></i>待处理 <b>{{ stats.pending }}</b></span>
          <span :class="{ 'has-failures': stats.failed }"><i class="status-seg-failed"></i>失败 <b>{{ stats.failed }}</b></span>
          <span v-if="stats.skipped"><i class="status-seg-skipped"></i>已跳过 <b>{{ stats.skipped }}</b></span>
          <span>{{ showStats ? '收起 −' : '详情 ＋' }}</span>
        </button>
        <div v-if="statusSegments.length" class="status-progress-bar" aria-hidden="true">
          <span
            v-for="seg in statusSegments"
            :key="seg.key"
            :class="seg.cls"
            :style="{ width: `${seg.pct}%` }"
          ></span>
        </div>
      </div>

      <FileStatusSummary
        v-if="showStats"
        class="workspace-status"
        :stats="stats"
        :loading="statsLoading"
        :retry-failed-loading="reparseFailedLoading"
        :error="statsError"
        :title="
          currentKb && currentKb.id !== null ? '知识库文件状态' : '全局文件状态'
        "
        :subtitle="statsSubtitle"
        @retry="fetchStats(getCurrentKbId())"
        @reparse-failed="handleReparseFailedFiles"
        @locate-file="handleLocateFile"
      />

      <!-- Loading Skeleton -->
      <div v-if="loading" class="space-y-3" role="status" aria-label="正在加载知识库内容">
        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
          <div v-for="i in 3" :key="`kb-sk-${i}`" class="skeleton-card space-y-2.5">
            <div class="skeleton-line w-1/2"></div>
            <div class="skeleton-line w-5/6"></div>
            <div class="skeleton-line w-1/3"></div>
          </div>
        </div>
        <div class="skeleton-card space-y-3">
          <div v-for="i in 4" :key="`file-sk-${i}`" class="skeleton-line w-full h-5"></div>
        </div>
      </div>

      <!-- Error -->
      <div
        v-else-if="error"
        class="library-error rounded-xl border py-16 text-center"
      >
        <p class="mb-3">{{ error }}</p>
        <button type="button" class="secondary-button" @click="loadKbContent(getCurrentKbId(), { emitRoute: false })">
          重试
        </button>
      </div>

      <!-- Empty State -->
      <div
        v-else-if="childrenKbs.length === 0 && files.length === 0 && !filtering"
        class="rounded-xl border border-dashed border-slate-300 bg-white py-16 text-center"
      >
        <div
          class="w-12 h-12 bg-slate-100 text-slate-400 rounded-xl flex items-center justify-center mx-auto mb-4"
        >
          <ResourceIcon type="folder" class="w-6 h-6" />
        </div>
        <p class="text-slate-600 font-medium">这里还没有资料</p>
        <p class="text-xs text-slate-400 mt-1">
          可先新建知识库分类整理，或直接上传第一份文件。
        </p>
        <div class="mt-5 flex items-center justify-center gap-3">
          <button
            type="button"
            class="secondary-button"
            @click="openCreateKnowledgeBase(currentKb?.id ? currentKb : null)"
          >
            ＋ 新建知识库
          </button>
          <button type="button" class="primary-button" @click="emit('upload')">
            上传第一份文件
          </button>
        </div>
      </div>

      <!-- Grid for KBs and Files -->
      <div v-else class="resource-stream">
        <!-- Child KBs -->
        <section v-if="childrenKbs.length > 0">
          <h2 class="library-section-title">
            {{ currentKb?.id ? '子知识库' : '知识库列表' }} <span>{{ totalKbs }}</span>
          </h2>
          <div class="kb-list">
            <div
              v-for="kb in childrenKbs"
              :key="`kb-${kb.id}`"
              role="button"
              tabindex="0"
              :aria-label="`进入知识库 ${kb.name}`"
              class="kb-card"
              @click="navigateToKb(kb.id)"
              @keydown.enter="navigateToKb(kb.id)"
              @keydown.space.prevent="navigateToKb(kb.id)"
            >
              <div class="kb-card-top">
                <ResourceIcon type="folder" class="kb-resource-icon" />
                <span v-if="kb.kb_type === 'storage'" class="kb-storage">存储型</span>
                <!-- Compact actions: Wiki, Graph, Overflow menu -->
                <div class="flex items-center gap-0.5 shrink-0" @click.stop @keydown.enter.stop @keydown.space.stop>
                  <button
                    v-if="kb.kb_type !== 'storage'"
                    type="button"
                    class="p-1.5 text-slate-400 hover:text-purple-500 hover:bg-purple-50 rounded-md transition-all"
                    title="知识图谱"
                    aria-label="打开知识图谱"
                    @click="openKbGraph(kb)"
                  >
                    <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <circle cx="12" cy="12" r="3" />
                      <circle cx="4" cy="8" r="2" />
                      <circle cx="20" cy="8" r="2" />
                      <circle cx="4" cy="16" r="2" />
                      <circle cx="20" cy="16" r="2" />
                      <line x1="6" y1="8" x2="9" y2="10" />
                      <line x1="18" y1="8" x2="15" y2="10" />
                      <line x1="6" y1="16" x2="9" y2="14" />
                      <line x1="18" y1="16" x2="15" y2="14" />
                    </svg>
                  </button>
                  <button
                    v-if="kb.kb_type !== 'storage'"
                    type="button"
                    class="p-1.5 text-slate-400 hover:text-blue-500 hover:bg-blue-50 rounded-md transition-all"
                    title="知识库 Wiki"
                    aria-label="打开知识库 Wiki"
                    @click="openKbWiki(kb)"
                  >
                    <svg
                      class="w-4 h-4"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="1.8"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      viewBox="0 0 24 24"
                    >
                      <path d="M5 5.5A2.5 2.5 0 0 1 7.5 3H19v14H7.5A2.5 2.5 0 0 0 5 19.5z" />
                      <path d="M5 19.5A2.5 2.5 0 0 1 7.5 17H19v4H7.5A2.5 2.5 0 0 1 5 19.5z" />
                      <path d="M9 7.5h6M9 11h4" />
                    </svg>
                  </button>
                  <details
                    v-if="
                      kb.current_user_permission === 'admin' ||
                      kb.current_user_permission === 'editor'
                    "
                    v-menu
                    class="kb-card-menu"
                    @keydown.esc.stop="dismissKbMenu"
                  >
                    <summary :aria-label="`${kb.name} 更多管理操作`" title="更多操作">•••</summary>
                    <div class="kb-card-menu-items" role="menu">
                      <button
                        v-if="kb.current_user_permission === 'admin'"
                        type="button"
                        role="menuitem"
                        @click="(e) => handleTogglePublic(e, kb)"
                      >
                        <span>{{ kb.is_public ? '设为私有' : '设为公开' }}</span>
                      </button>
                      <button
                        v-if="kb.current_user_permission === 'admin'"
                        type="button"
                        role="menuitem"
                        @click="
                          (e) => {
                            closeKbMenu(e)
                            openPermissionModal(kb)
                          }
                        "
                      >
                        <span>权限管理</span>
                      </button>
                      <div v-if="kb.kb_type !== 'storage'" class="kb-priority-row">
                        <span>解析优先级</span>
                        <input
                          v-model.number="priorityDrafts[kb.id]"
                          type="number"
                          min="0"
                          max="100"
                          step="1"
                          aria-label="解析优先级"
                          :disabled="prioritySaving[kb.id]"
                          @change="(e) => handleSaveParsePriority(e, kb)"
                        />
                      </div>
                      <button
                        v-if="kb.kb_type !== 'storage'"
                        type="button"
                        role="menuitem"
                        :disabled="childKbReparseLoading[kb.id]"
                        @click="(e) => handleReparseChildKb(e, kb)"
                      >
                        <span>{{ childKbReparseLoading[kb.id] ? '重新解析中...' : '重新解析' }}</span>
                      </button>
                      <button
                        v-if="kb.current_user_permission === 'admin'"
                        type="button"
                        role="menuitem"
                        class="danger-item"
                        @click="(e) => handleDeleteKb(e, kb)"
                      >
                        <span>删除知识库</span>
                      </button>
                    </div>
                  </details>
                </div>
              </div>
              <div>
                <h3 class="truncate" :title="kb.name">{{ kb.name }}</h3>
                <p class="kb-description truncate" :title="kb.description">
                  {{ kb.description || '暂无描述' }}
                </p>
              </div>

              <div class="kb-meta tabular-nums">
                <div class="flex items-center gap-3">
                  <span>{{ kb.children_kb_count || 0 }} 个子库</span>
                  <span>{{ kb.file_count || 0 }} 个文件</span>
                </div>
                <div class="flex items-center gap-1.5">
                  <span
                    class="px-1.5 py-0.5 text-[11px] rounded-full border"
                    :class="
                      kb.is_public
                        ? 'bg-emerald-50 text-emerald-700 border-emerald-200'
                        : 'bg-slate-50 text-slate-500 border-slate-200'
                    "
                  >
                    {{ kb.is_public ? '公开' : '私有' }}
                  </span>
                  <span
                    v-if="kb.current_user_permission"
                    class="px-1.5 py-0.5 text-[11px] rounded-full border"
                    :class="{
                      'bg-purple-50 text-purple-600 border-purple-200':
                        kb.current_user_permission === 'admin',
                      'bg-blue-50 text-blue-600 border-blue-200':
                        kb.current_user_permission === 'editor',
                      'bg-slate-50 text-slate-500 border-slate-200':
                        kb.current_user_permission === 'viewer',
                    }"
                  >
                    {{
                      kb.current_user_permission === 'admin'
                        ? '管理员'
                        : kb.current_user_permission === 'editor'
                          ? '可写'
                          : '只读'
                    }}
                  </span>
                </div>
              </div>
            </div>
          </div>
        </section>

        <!-- Files -->
        <section class="file-section" v-if="files.length > 0 || currentKb?.id !== null">
          <div
            class="file-heading"
          >
            <h2 class="library-section-title">
              {{ currentKb?.id == null ? '待归类文件' : '文件列表' }} <span>{{ totalFiles }}</span>
            </h2>
            <div
              v-if="currentKb?.id !== null"
              class="flex w-full flex-wrap items-center gap-2 sm:w-auto"
            >
              <input
                v-model="fileFilterName"
                type="text"
                placeholder="文件名搜索"
                aria-label="文件名搜索"
                class="min-w-0 flex-1 px-3 py-2 text-sm border border-slate-200 rounded-lg focus:outline-none focus:ring-2 focus:ring-blue-500 sm:w-40 sm:flex-none"
                @keyup.enter="applyFileFilters"
              />
              <input
                v-model="fileFilterTag"
                type="text"
                placeholder="标签筛选"
                aria-label="标签筛选"
                class="min-w-0 flex-1 px-3 py-2 text-sm border border-slate-200 rounded-lg focus:outline-none focus:ring-2 focus:ring-blue-500 sm:w-32 sm:flex-none"
                @keyup.enter="applyFileFilters"
              />
              <button
                type="button"
                class="secondary-button button-sm"
                @click="applyFileFilters"
              >
                筛选
              </button>
            </div>
          </div>

          <div v-if="selectedFileIds.length" class="batch-toolbar m-3">
            <span class="tabular-nums">已选择 {{ selectedFileIds.length }} 个文件</span>
            <button type="button" :disabled="batchBusy" @click="batchMoveOpen = true">
              批量移动
            </button>
            <button
              type="button"
              class="text-red-600"
              :disabled="batchBusy"
              @click="handleBatchDeleteFiles"
            >
              {{ batchBusy ? '处理中...' : '批量删除' }}
            </button>
            <button type="button" :disabled="batchBusy" @click="selectedFileIds = []">
              取消选择
            </button>
          </div>

          <div v-if="files.length" class="file-table-head">
            <div class="flex items-center justify-center">
              <input
                type="checkbox"
                aria-label="全选当前列表文件"
                :checked="allVisibleSelected"
                class="h-4 w-4 rounded border-slate-300"
                @change="toggleSelectAllFiles($event.target.checked)"
              />
            </div>
            <span>文件名</span>
            <span>状态</span>
            <span>切片方式</span>
            <span>上传时间</span>
            <span class="text-right">操作</span>
          </div>

          <div class="file-list">
            <p v-if="!files.length" class="empty-state">
              没有符合条件的文件，请调整文件名或标签后重试。
            </p>
            <FileCard
              v-for="file in files"
              :key="`file-${file.id}`"
              :id="`file-card-${file.id}`"
              :file="file"
              :kb-type="currentKb?.kb_type"
              :highlighted="locatedFileId === file.id"
              selectable
              :selected="selectedFileIds.includes(file.id)"
              flat
              @toggle-select="toggleFileSelection"
              @updated="handleFileAction"
              @deleted="handleFileAction"
              @open-detail="activeFileDetail = $event"
              @open-slices="activeFileSlices = $event"
              @open-tags="activeFileTags = $event"
              @open-settings="activeFileSettings = $event"
              @open-move="activeFileMove = $event"
              @open-graph="activeFileGraph = $event"
              @open-archive="activeFileArchive = $event"
            />
          </div>
        </section>

        <div
          ref="listSentinel"
          class="flex min-h-14 items-center justify-center text-xs text-slate-400"
        >
          <span v-if="loadingMore">正在加载更多内容...</span>
          <button
            v-else-if="hasMoreContent"
            type="button"
            class="plain-button"
            @click="loadMoreContent"
          >
            加载更多
          </button>
          <span v-else>已加载全部内容</span>
        </div>
      </div>

      <!-- Shared single-instance file modals -->
      <Teleport to="body">
        <div
          v-if="activeFileDetail"
          v-dialog
          role="dialog"
          aria-modal="true"
          aria-label="文件详情"
          class="detail-overlay"
          @click.self="activeFileDetail = null"
          @keydown.esc="activeFileDetail = null"
        >
          <FileDetail :file="activeFileDetail" @close="activeFileDetail = null" />
        </div>
      </Teleport>

      <FileSlices
        v-if="activeFileSlices"
        :file="activeFileSlices"
        @close="activeFileSlices = null"
      />

      <FileTagsModal
        :file="activeFileTags"
        @close="activeFileTags = null"
        @updated="handleFileAction"
      />

      <FileSliceSettingsModal
        :file="activeFileSettings"
        @close="activeFileSettings = null"
        @updated="handleFileAction"
      />

      <KnowledgeBaseSelector
        :show="Boolean(activeFileMove)"
        @close="activeFileMove = null"
        @select="handleMoveFileToKb"
      />

      <KnowledgeBaseSelector
        :show="batchMoveOpen"
        @close="batchMoveOpen = false"
        @select="handleBatchMoveToKb"
      />

      <KnowledgeGraph
        v-if="activeFileGraph"
        :file-id="activeFileGraph.id"
        title="文件知识图谱"
        :subtitle="activeFileGraph.filename"
        @close="activeFileGraph = null"
      />

      <ArchiveViewer
        v-if="activeFileArchive"
        :file="activeFileArchive"
        @close="activeFileArchive = null"
      />

      <!-- Workspace modals -->
      <KbPermissionModal
        :kb="permissionModalKb || {}"
        :show="showPermissionModal"
        @close="showPermissionModal = false"
      />

      <KnowledgeGraph
        v-if="graphScope"
        :kb-id="graphScope.kbId"
        :title="graphScope.title"
        :subtitle="graphScope.subtitle"
        @close="graphScope = null"
      />

      <WikiBrowser
        v-if="wikiScope"
        :kb-id="wikiScope.kbId"
        :title="wikiScope.title"
        :subtitle="wikiScope.subtitle"
        :can-edit="wikiScope.canEdit"
        @close="wikiScope = null"
        @locate-file="handleLocateFile"
      />

      <KnowledgeBaseExportModal
        :show="showExportModal"
        :records="exportRecords"
        @close="showExportModal = false"
        @clear-records="clearExportRecords"
        @exported="addExportRecord"
      />
    </div>
  </div>
</template>
