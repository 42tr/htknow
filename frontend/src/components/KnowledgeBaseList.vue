<script setup>
import { ref, onMounted, onBeforeUnmount, computed, nextTick, watch } from 'vue'
import { api } from '../api'
import { vDialog, vMenu } from '../dialog'
import { confirmDialog, toast } from '../feedback'
import { ensureSliceTypes, setCurrentKb } from '../store'
import { BookOpen, CheckCheck, ChevronDown, ChevronRight, ChevronUp, Download, Ellipsis, Eye, FileText, Folder, FolderInput, FolderPlus, Globe, HardDrive, House, Lock, Network, Pencil, RefreshCw, Search, ShieldCheck, Trash2, Upload, Users, X } from '@lucide/vue'
import FileStatusIcon from './FileStatusIcon.vue'
import IconButton from './IconButton.vue'
import IconLabel from './IconLabel.vue'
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
    title: kbId ? '知识图谱' : '全局知识图谱',
    subtitle: kbId ? currentKb.value.name : '',
  }
}

const openKbGraph = (kb) => {
  graphScope.value = {
    kbId: kb.id,
    title: '知识图谱',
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
  toast.success('知识库已导出')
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

const permissions = {
  admin: { icon: ShieldCheck, label: '管理员' },
  editor: { icon: Pencil, label: '可写' },
  viewer: { icon: Eye, label: '只读' },
}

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
      目录
      <component :is="directoryOpen ? ChevronUp : ChevronDown" :size="16" aria-hidden="true" />
    </button>
    <aside id="library-directory" class="directory-panel" aria-label="资料目录" :class="{ expanded: directoryOpen }">
      <div class="directory-root-row" :class="{ active: currentKb?.id == null }">
        <button type="button" class="directory-root" @click="navigateToKb(null)">
          <ResourceIcon type="library" class="directory-root-icon" />
          <span>全部知识库</span>
        </button>
        <IconButton :icon="Download" label="导出知识库" class="compact" @click="showExportModal = true" />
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
          <nav v-if="currentKb?.id" class="kb-breadcrumbs" aria-label="知识库路径">
            <IconButton :icon="House" class="compact" label="全部知识库" @click="navigateToKb(null)" />
            <template v-for="crumb in breadcrumbs" :key="crumb.id">
              <ChevronRight :size="14" aria-hidden="true" />
              <button type="button" @click="navigateToKb(crumb.id)">{{ crumb.name }}</button>
            </template>
            <ChevronRight :size="14" aria-hidden="true" />
            <h1 aria-current="page" class="min-w-0 line-clamp-2" :title="currentKb.name">{{ currentKb.name }}</h1>
          </nav>
          <h1 v-else>全部知识库</h1>
          <p v-if="currentKb?.description" class="truncate" :title="currentKb.description">{{ currentKb.description }}</p>
        </div>
        <div class="workspace-toolbar-actions">
          <IconButton v-if="currentKb?.id" :icon="BookOpen" class="secondary-button" label="知识库 Wiki" @click="openWorkspaceWiki" />
          <IconButton :icon="Network" class="secondary-button" label="知识图谱" @click="openWorkspaceGraph" />
          <IconButton
            :icon="FolderPlus"
            class="primary-button"
            label="新建知识库"
            @click="openCreateKnowledgeBase(currentKb?.id ? currentKb : null)"
          />
        </div>
      </div>

      <div v-if="stats.total || statsError || showStats" class="status-strip-wrap">
        <button
          type="button"
          class="status-strip tabular-nums"
          :aria-expanded="showStats"
          :title="showStats ? '收起文件状态' : '查看文件状态'"
          @click="showStats = !showStats"
        >
          <strong>文件状态</strong>
          <span v-if="statsError" class="text-red-600">{{ statsError }}</span>
          <template v-else>
            <FileStatusIcon v-for="seg in statusSegments" :key="seg.key" :state="seg.key">
              <b>{{ stats[seg.key] }}</b>
            </FileStatusIcon>
          </template>
          <component :is="showStats ? ChevronUp : ChevronDown" class="ml-auto" :size="18" aria-hidden="true" />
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
        <IconButton :icon="RefreshCw" label="重试" class="secondary-button" @click="loadKbContent(getCurrentKbId(), { emitRoute: false })" />
      </div>

      <div
        v-else-if="!childrenKbs.length && !files.length && !filtering"
        class="rounded-xl border border-dashed border-slate-300 bg-white py-16 text-center"
      >
        <p class="text-slate-500 mb-4">暂无资料</p>
        <IconButton :icon="Upload" class="primary-button" label="上传文件" @click="emit('upload')" />
      </div>

      <!-- Grid for KBs and Files -->
      <div v-else class="resource-stream">
        <!-- Child KBs -->
        <section v-if="childrenKbs.length > 0">
          <h2 class="library-section-title">
            {{ currentKb?.id ? '子知识库' : '知识库' }} <span>{{ totalKbs }}</span>
          </h2>
          <div class="kb-list">
            <article
              v-for="kb in childrenKbs"
              :key="`kb-${kb.id}`"
              class="kb-card"
              @click="navigateToKb(kb.id)"
            >
              <div class="kb-card-top">
                <span class="inline-flex" :title="kb.kb_type === 'storage' ? '仅存储' : '知识库'">
                  <component :is="kb.kb_type === 'storage' ? HardDrive : Folder" class="kb-resource-icon" aria-hidden="true" />
                </span>
                <h3>
                  <button
                    type="button"
                    class="block max-w-full truncate text-left"
                    :title="kb.name"
                    :aria-label="`进入知识库 ${kb.name}${kb.kb_type === 'storage' ? '，仅存储' : ''}`"
                    @click.stop="navigateToKb(kb.id)"
                  >{{ kb.name }}</button>
                </h3>
                <div class="flex items-center shrink-0" @click.stop>
                  <template v-if="kb.kb_type !== 'storage'">
                    <IconButton :icon="Network" class="compact" label="打开知识图谱" @click="openKbGraph(kb)" />
                    <IconButton :icon="BookOpen" class="compact" label="打开知识库 Wiki" @click="openKbWiki(kb)" />
                  </template>
                  <details
                    v-if="
                      kb.current_user_permission === 'admin' ||
                      kb.current_user_permission === 'editor'
                    "
                    v-menu
                    class="kb-card-menu"
                    @keydown.esc.stop="dismissKbMenu"
                  >
                    <summary :aria-label="`${kb.name} 更多管理操作`" title="更多操作"><Ellipsis :size="17" aria-hidden="true" /></summary>
                    <div class="kb-card-menu-items" role="menu">
                      <button
                        v-if="kb.current_user_permission === 'admin'"
                        type="button"
                        role="menuitem"
                        @click="(e) => handleTogglePublic(e, kb)"
                      >
                        <component :is="kb.is_public ? Lock : Globe" :size="16" aria-hidden="true" />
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
                        <Users :size="16" aria-hidden="true" /> 权限管理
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
                        <RefreshCw :size="16" :class="{ 'animate-spin': childKbReparseLoading[kb.id] }" aria-hidden="true" /> 重新解析
                      </button>
                      <button
                        v-if="kb.current_user_permission === 'admin'"
                        type="button"
                        role="menuitem"
                        class="danger-item"
                        @click="(e) => handleDeleteKb(e, kb)"
                      >
                        <Trash2 :size="16" aria-hidden="true" /> 删除
                      </button>
                    </div>
                  </details>
                </div>
              </div>
              <div class="kb-meta tabular-nums">
                <IconLabel :icon="Folder" label="子知识库">{{ kb.children_kb_count || 0 }}</IconLabel>
                <IconLabel :icon="FileText" label="文件">{{ kb.file_count || 0 }}</IconLabel>
                <IconLabel :icon="kb.is_public ? Globe : Lock" :label="kb.is_public ? '公开' : '私有'" class="ml-auto" />
                <IconLabel
                  v-if="permissions[kb.current_user_permission]"
                  v-bind="permissions[kb.current_user_permission]"
                />
              </div>
            </article>
          </div>
        </section>

        <!-- Files -->
        <section class="file-section" v-if="files.length > 0 || currentKb?.id !== null">
          <div
            class="file-heading"
          >
            <h2 class="library-section-title">
              {{ currentKb?.id == null ? '待归类文件' : '文件' }} <span>{{ totalFiles }}</span>
            </h2>
            <div
              v-if="currentKb?.id !== null"
              class="flex w-full flex-wrap items-center gap-2 sm:w-auto"
            >
              <input
                v-model="fileFilterName"
                type="text"
                placeholder="文件名"
                aria-label="文件名搜索"
                class="min-w-0 flex-1 px-3 py-2 text-sm border border-slate-200 rounded-lg focus:outline-none focus:ring-2 focus:ring-blue-500 sm:w-40 sm:flex-none"
                @keyup.enter="applyFileFilters"
              />
              <input
                v-model="fileFilterTag"
                type="text"
                placeholder="标签"
                aria-label="标签筛选"
                class="min-w-0 flex-1 px-3 py-2 text-sm border border-slate-200 rounded-lg focus:outline-none focus:ring-2 focus:ring-blue-500 sm:w-32 sm:flex-none"
                @keyup.enter="applyFileFilters"
              />
              <IconButton :icon="Search" label="筛选文件" class="secondary-button" @click="applyFileFilters" />
            </div>
          </div>

          <div v-if="selectedFileIds.length" class="batch-toolbar m-3">
            <IconLabel :icon="CheckCheck" label="已选文件" class="tabular-nums">{{ selectedFileIds.length }}</IconLabel>
            <IconButton :icon="FolderInput" label="批量移动" :disabled="batchBusy" @click="batchMoveOpen = true" />
            <IconButton :icon="Trash2" class="danger" label="批量删除" :disabled="batchBusy" @click="handleBatchDeleteFiles" />
            <IconButton :icon="X" label="取消选择" :disabled="batchBusy" @click="selectedFileIds = []" />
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
              {{ filtering ? '无匹配文件' : '暂无文件' }}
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

        <div v-if="hasMoreContent || loadingMore" ref="listSentinel" class="mt-3 text-center">
          <IconButton :icon="ChevronDown" label="加载更多" :busy="loadingMore" :disabled="loadingMore" @click="loadMoreContent" />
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
        :selected-id="currentKb?.id"
        @close="activeFileMove = null"
        @select="handleMoveFileToKb"
      />

      <KnowledgeBaseSelector
        :show="batchMoveOpen"
        :selected-id="currentKb?.id"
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
