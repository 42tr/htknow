<template>
  <div
    :class="[
      'overflow-hidden bg-cm-canvas font-cm-sans text-cm-primary',
      embedded ? 'h-full min-h-full' : 'min-h-screen'
    ]"
  >
    <header v-if="!embedded" class="flex h-[60px] items-center gap-7 border-b border-cm-divider bg-cm-panel px-[22px] max-[980px]:gap-3">
      <div class="flex min-w-[300px] items-center gap-3 text-xl max-[980px]:min-w-0">
        <img class="h-8 w-8 rounded-md object-contain" :src="systemInfo.appLogo" alt="" />
        <strong class="max-[980px]:hidden">{{ systemInfo.appName }}</strong>
        <span class="rounded-[7px] border border-cm-default bg-cm-accent-soft px-2 py-0.5 text-xs text-cm-accent max-[980px]:hidden">
          {{ systemInfo.appVersion }}
        </span>
      </div>

      <nav class="flex flex-1 items-center justify-center gap-3" aria-label="主导航">
        <IconButton :icon="Grid" label="任务视图" @click="router.push('/')" />
        <IconButton :icon="List" label="流程管理" @click="router.push('/task-center')" />
        <IconButton :icon="Collection" label="知识空间" aria-current="page" primary />
      </nav>

      <div class="flex items-center gap-3">
        <IconButton :icon="Refresh" label="刷新" @click="refreshAll" />
        <span class="inline-flex h-[34px] w-[34px] items-center justify-center rounded-full bg-[var(--cm-brand-gradient-diagonal)] font-bold text-cm-inverse">{{ userInitial }}</span>
        <span class="text-cm-secondary max-[980px]:hidden">{{ currentUser?.username || '用户' }}</span>
      </div>
    </header>

    <main
      class="grid min-h-0 grid-cols-[300px_minmax(0,1fr)] bg-cm-canvas max-[980px]:grid-cols-1 max-[980px]:grid-rows-[auto_minmax(0,1fr)]"
      :class="embedded ? 'h-full' : 'h-[calc(100vh-60px)]'"
    >
      <aside class="space-directory min-h-0 overflow-auto border-r border-cm-divider bg-cm-sidebar p-4 max-[980px]:max-h-[46dvh] max-[980px]:border-r-0 max-[980px]:border-b max-[980px]:py-3">
        <div class="flex items-center gap-2 min-[981px]:flex-wrap">
          <h2 class="mr-auto text-lg font-semibold max-[980px]:sr-only">知识空间</h2>
          <IconButton
            class="min-[981px]:hidden"
            :icon="directoryOpen ? ArrowUp : ArrowDown"
            :label="directoryOpen ? '收起目录' : '展开目录'"
            :aria-expanded="directoryOpen"
            aria-controls="space-list"
            @click="directoryOpen = !directoryOpen"
          />
          <IconButton class="max-[980px]:order-last" :icon="FolderAdd" label="新建知识库" primary @click="openCreateDialog" />
          <label class="flex h-10 min-w-0 flex-1 items-center gap-2 rounded-[9px] border border-cm-default bg-cm-input px-3 text-cm-tertiary min-[981px]:mt-2 min-[981px]:basis-full">
            <el-icon aria-hidden="true"><Search /></el-icon>
            <input
              v-model="kbFilter"
              class="min-w-0 flex-1 bg-transparent text-cm-primary outline-none placeholder:text-cm-tertiary"
              aria-label="搜索知识库"
              placeholder="搜索知识库"
              @focus="directoryOpen = true"
              @keydown.esc="directoryOpen = false"
            />
          </label>
        </div>
        <div id="space-list" :class="{ 'max-[980px]:hidden': !directoryOpen }">
          <section v-for="group in directoryGroups" :key="group.label" class="mt-4" :aria-label="group.label">
            <div v-for="kb in group.items" :key="kb.id" :class="getKnowledgeItemClasses(kb)">
              <button
                type="button"
                class="flex min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-lg py-3 pl-3 text-left"
                :aria-current="selectedKbId === kb.id ? 'true' : undefined"
                :title="group.label + ' · ' + channelKbName(kb.name)"
                @click="directoryOpen = false; selectKnowledgeBase(kb)"
              >
                <el-icon class="shrink-0 text-cm-accent" aria-hidden="true"><component :is="group.icon" /></el-icon>
                <span class="truncate font-semibold">{{ channelKbName(kb.name) }}</span>
                <span class="ml-auto text-xs text-cm-tertiary" :title="(kb.file_count || 0) + ' 个文档'">
                  {{ kb.file_count || 0 }}<span class="sr-only"> 个文档</span>
                </span>
              </button>
              <IconButton :icon="EditPen" :label="'编辑 ' + channelKbName(kb.name)" @click="openEditDialog(kb)" />
              <IconButton :icon="Delete" :label="'删除 ' + channelKbName(kb.name)" class="space-delete" @click="removeKnowledgeBase(kb)" />
            </div>
          </section>
          <p v-if="!listLoading && !filteredKnowledgeBases.length" class="py-4 text-center text-sm text-cm-tertiary">
            {{ kbFilter.trim() ? '无匹配项' : '暂无知识库' }}
          </p>
          <nav v-if="kbTotal > KB_PAGE_SIZE" class="mt-4 flex items-center justify-between border-t border-cm-divider pt-3 text-sm text-cm-tertiary" aria-label="知识库分页">
            <IconButton :icon="ArrowLeft" label="上一页" :disabled="kbPage <= 1 || listLoading" @click="changeKbPage(kbPage - 1)" />
            <span>{{ kbPage }} / {{ kbTotalPages }}</span>
            <IconButton :icon="ArrowRight" label="下一页" :disabled="kbPage >= kbTotalPages || listLoading" @click="changeKbPage(kbPage + 1)" />
          </nav>
        </div>
      </aside>

      <section class="min-h-0 min-w-0 overflow-auto bg-cm-canvas px-7 pb-10 pt-[22px] text-cm-primary max-[980px]:p-4">
        <section class="space-heading flex items-center justify-between gap-3 border border-cm-default p-4">
          <div class="min-w-0 [overflow-wrap:anywhere]">
            <div class="flex items-center gap-2.5">
              <span v-if="selectedKbId" class="inline-flex text-cm-accent" :title="isSelectedPublic ? '全平台公开' : '仅自己可见'">
                <el-icon :size="19" aria-hidden="true"><component :is="isSelectedPublic ? Unlock : Lock" /></el-icon>
                <span class="sr-only">{{ isSelectedPublic ? '全平台公开' : '仅自己可见' }}</span>
              </span>
              <h1 class="m-0 text-xl font-semibold">{{ channelKbName(selectedDetail?.name || selectedKb?.name) || '知识库' }}</h1>
            </div>
            <p v-if="selectedDetail?.description || selectedKb?.description" class="ml-7 mt-1 text-sm text-cm-tertiary">
              {{ selectedDetail?.description || selectedKb?.description }}
            </p>
          </div>
          <IconButton :icon="RefreshRight" label="重新解析知识库" :disabled="!selectedKbId || actionLoading" @click="reparseSelected" />
        </section>

        <section v-if="isSelectedChannelKb" class="mt-4 flex flex-wrap items-center gap-2" aria-label="频道资料" :aria-busy="channelOverviewLoading">
          <button
            v-for="card in channelOverviewCards"
            :key="card.key"
            type="button"
            class="inline-flex max-w-full cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-sm transition hover:border-cm-focus"
            :class="activeChannelTag === card.tag ? 'border-cm-focus bg-cm-accent-soft text-cm-accent' : 'border-cm-default bg-cm-surface'"
            :aria-pressed="activeChannelTag === card.tag"
            @click="selectChannelTag(card.tag)"
          >
            <el-icon aria-hidden="true"><component :is="card.icon" /></el-icon>
            <span class="truncate">{{ card.label }}</span>
            <span class="tabular-nums">{{ channelOverviewLoading ? '—' : card.count }}</span>
          </button>
          <span class="ml-auto inline-flex" :class="statusBreakdown.processing ? 'text-cm-info' : 'text-cm-success'"
            :title="statusBreakdown.processing ? '同步处理中' : '自动同步'">
            <el-icon aria-hidden="true"><Refresh :class="{ 'animate-spin': statusBreakdown.processing }" /></el-icon>
            <span class="sr-only">{{ statusBreakdown.processing ? '同步处理中' : '自动同步' }}</span>
          </span>
        </section>

        <input ref="fileInputRef" type="file" multiple class="hidden" @change="handleFilePicked" />
        <button
          type="button"
          aria-label="上传文件"
          title="点击或拖入文件上传"
          class="mt-4 flex min-h-20 w-full cursor-pointer items-center justify-center rounded-xl border border-dashed text-cm-accent transition hover:border-cm-focus hover:bg-cm-accent-soft disabled:cursor-not-allowed disabled:opacity-55 max-[640px]:min-h-16"
          :class="isDragging ? 'border-cm-focus bg-cm-accent-soft' : 'border-cm-default bg-cm-surface'"
          :disabled="!selectedKbId || actionLoading"
          @click="fileInputRef?.click()"
          @dragenter.prevent="isDragging = true"
          @dragover.prevent="isDragging = true"
          @dragleave.prevent="isDragging = false"
          @drop.prevent="handleDrop"
        >
          <el-icon :size="36" class="pointer-events-none" aria-hidden="true"><UploadFilled /></el-icon>
        </button>

        <section class="mt-4 rounded-xl border border-cm-default bg-cm-surface p-4 max-[640px]:p-3">
          <form class="flex items-center gap-2" role="search" @submit.prevent="runSearch">
            <input
              v-model="searchQuery"
              class="h-10 min-w-0 flex-1 rounded-lg border border-cm-default bg-cm-input px-3.5 text-cm-primary outline-none placeholder:text-cm-tertiary focus:border-cm-focus"
              aria-label="搜索文档"
              placeholder="搜索文档"
            />
            <IconButton type="submit" :icon="Search" label="搜索" primary :busy="searchLoading" :disabled="!selectedKbId || !searchQuery.trim() || searchLoading" />
          </form>
          <div v-if="searchResults.length" class="mt-4 grid gap-2.5">
            <div class="flex items-center justify-between text-[13px] text-cm-secondary">
              <span>{{ searchResults.length }} 条结果</span>
              <IconButton :icon="Close" label="关闭检索结果" @click="clearSearchResults" />
            </div>
            <article v-for="item in searchResults" :key="item.wiki ? 'wiki-' + item.wiki.page.id : item.id" class="min-w-0 rounded-lg border border-cm-default bg-cm-surface-muted px-3.5 py-3">
              <div class="flex items-center justify-between gap-3.5">
                <strong class="break-all">{{ item.wiki?.page?.title || item.file?.filename || `切片 #${item.id}` }}</strong>
                <span class="shrink-0 text-xs text-cm-accent">{{ formatScore(item.score) }}</span>
              </div>
              <p class="my-2 overflow-hidden text-cm-primary [display:-webkit-box] [-webkit-box-orient:vertical] [-webkit-line-clamp:3]">{{ item.content }}</p>
              <small v-if="item.kb?.name && item.kb.name !== selectedDetail?.name" class="text-cm-tertiary">{{ item.kb.name }}</small>
            </article>
          </div>
          <div class="my-3 flex flex-wrap items-center justify-between gap-2 text-sm text-cm-tertiary">
            <h2 class="inline-flex items-center gap-1.5 font-semibold text-cm-heading" title="文档">
              <el-icon aria-hidden="true"><Files /></el-icon>
              <span class="sr-only">文档</span>{{ documentTotal }}
              <span v-if="activeChannelTagLabel">· {{ activeChannelTagLabel }}</span>
            </h2>
            <div class="flex items-center gap-4 tabular-nums">
              <span v-for="item in statusCounts" :key="item.label" :title="item.label" class="inline-flex items-center gap-1">
                <span :class="item.tone" class="inline-flex" aria-hidden="true"><el-icon><component :is="item.icon" /></el-icon></span>
                <span class="sr-only">{{ item.label }}</span>{{ item.count }}
              </span>
            </div>
          </div>
          <div v-if="detailLoading" class="p-9 text-center text-cm-tertiary" role="status">
            <el-icon class="animate-spin" aria-hidden="true"><Loading /></el-icon>
            <span class="sr-only">加载文档</span>
          </div>
          <div v-else-if="!documentTotal" class="p-9 text-center text-cm-tertiary">暂无文档</div>
          <div v-else class="border-t border-cm-divider">
            <div
              v-for="file in files"
              :key="file.id"
              class="grid min-h-[52px] grid-cols-[22px_minmax(0,1fr)_78px_36px_156px] items-center gap-2 border-b border-cm-divider last:border-0 max-[640px]:grid-cols-[minmax(0,1fr)_auto_36px] max-[640px]:gap-y-0 max-[640px]:py-2"
            >
              <span class="inline-flex text-cm-secondary max-[640px]:hidden" aria-hidden="true"><el-icon><Document /></el-icon></span>
              <span class="min-w-0 truncate max-[640px]:col-span-2" :title="file.filename">{{ cleanFilename(file.filename) }}</span>
              <span class="text-sm text-cm-tertiary max-[640px]:col-start-1 max-[640px]:row-start-2">{{ formatSize(file.size) }}</span>
              <el-popover v-if="isFailedStatus(file.status)" placement="top-end" trigger="click" width="min(330px, 80vw)" title="处理日志">
                <template #reference>
                  <IconButton :icon="CircleClose" danger label="处理失败，查看日志" />
                </template>
                <pre class="max-h-48 overflow-auto whitespace-pre-wrap break-words text-xs">{{ failureLogTitle(file) }}</pre>
              </el-popover>
              <span v-else class="inline-flex justify-center" :class="statusMeta(file.status).color" :title="statusMeta(file.status).text">
                <el-icon :size="18" aria-hidden="true"><component :is="statusMeta(file.status).icon" /></el-icon>
                <span class="sr-only">{{ statusMeta(file.status).text }}</span>
              </span>
              <div class="flex justify-end gap-1 max-[640px]:col-span-2">
                <IconButton v-if="isCompletedStatus(file.status)" :icon="Tickets" label="查看切片" @click="openSlicesDialog(file)" />
                <IconButton :icon="Download" label="下载" @click="downloadFile(file)" />
                <IconButton :icon="RefreshRight" label="重新解析" @click="reparseFile(file)" />
                <IconButton :icon="Delete" label="删除" class="space-delete" @click="removeFile(file)" />
              </div>
            </div>
          </div>
          <div v-if="!detailLoading && documentTotal > documentPageSize" class="mt-3.5 flex flex-wrap items-center justify-between gap-3 border-t border-cm-divider pt-3.5 text-[13px] text-cm-tertiary">
            <span>{{ documentPage }} / {{ documentPageCount }}</span>
            <div class="inline-flex flex-wrap items-center gap-1">
              <IconButton :icon="ArrowLeft" label="上一页" :disabled="documentPage <= 1" @click="changeDocumentPage(documentPage - 1)" />
              <button
                v-for="pageItem in documentPageItems"
                :key="pageItem"
                type="button"
                :class="getPaginationButtonClasses(pageItem === documentPage)"
                :aria-current="pageItem === documentPage ? 'page' : undefined"
                @click="changeDocumentPage(pageItem)"
              >
                {{ pageItem }}
              </button>
              <IconButton :icon="ArrowRight" label="下一页" :disabled="documentPage >= documentPageCount" @click="changeDocumentPage(documentPage + 1)" />
            </div>
          </div>
        </section>
      </section>
    </main>

    <el-dialog
      v-model="dialogOpen"
      class="space-dialog"
      width="min(460px, calc(100vw - 32px))"
      :title="dialogMode === 'create' ? '新建知识库' : '知识库设置'"
      :show-close="false"
      align-center
      destroy-on-close
    >
      <form class="grid gap-4" @submit.prevent="submitKnowledgeBase">
        <label class="flex flex-col gap-2 text-cm-secondary">
          名称
          <input v-model="kbForm.name" class="w-full rounded-lg border border-cm-default bg-cm-input px-3 py-2.5 text-cm-primary outline-none focus:border-cm-focus" required maxlength="50" />
        </label>
        <label class="flex flex-col gap-2 text-cm-secondary">
          描述
          <textarea v-model="kbForm.description" class="w-full resize-y rounded-lg border border-cm-default bg-cm-input px-3 py-2.5 text-cm-primary outline-none focus:border-cm-focus" rows="4" />
        </label>
        <label class="flex items-center gap-2 text-cm-secondary">
          <input v-model="kbForm.is_public" class="w-auto" type="checkbox" />
          全平台公开
        </label>
        <div class="flex justify-end gap-2.5">
          <IconButton :icon="Close" label="取消" @click="closeDialog" />
          <IconButton type="submit" :icon="Check" label="保存" primary :busy="actionLoading" :disabled="actionLoading" />
        </div>
      </form>
    </el-dialog>

    <el-dialog
      v-model="slicesDialogOpen"
      class="space-dialog"
      width="min(760px, calc(100vw - 32px))"
      :show-close="false"
      align-center
      destroy-on-close
      @closed="resetSlices"
    >
      <template #header="{ titleId }">
        <div class="flex items-center justify-between gap-4">
          <h2 :id="titleId" class="m-0 min-w-0 truncate" :title="activeSliceFile?.filename">
            <span class="sr-only">文件切片</span>{{ cleanFilename(activeSliceFile?.filename) }}
          </h2>
          <IconButton :icon="Close" label="关闭切片" @click="slicesDialogOpen = false" />
        </div>
      </template>
      <div v-if="slicesLoading" class="p-6 text-center text-cm-tertiary" role="status">
        <el-icon class="animate-spin" aria-hidden="true"><Loading /></el-icon>
        <span class="sr-only">加载切片</span>
      </div>
      <div v-else-if="!activeSlices.length" class="p-6 text-center text-cm-tertiary">暂无切片</div>
      <div v-else class="grid min-h-0 gap-2.5 overflow-auto pr-1">
        <article v-for="(slice, index) in activeSlices" :key="slice.id || index" class="rounded-lg border border-cm-default bg-cm-surface-muted px-3.5 py-3">
          <div class="mb-2 flex items-center justify-between gap-3">
            <strong>#{{ slice.index ?? slice.chunk_index ?? slice.slice_index ?? index + 1 }}</strong>
            <span v-if="slice.score != null" class="text-xs text-cm-accent">{{ formatScore(slice.score) }}</span>
          </div>
          <p class="m-0 whitespace-pre-wrap break-words leading-[1.6] text-cm-primary">{{ slice.content || slice.text || slice.chunk || slice.page_content || '无内容' }}</p>
        </article>
      </div>
    </el-dialog>
    <WikiBrowser
      v-if="wikiScope"
      :kb-id="wikiScope.kbId"
      :title="wikiScope.title"
      :subtitle="wikiScope.subtitle"
      :can-edit="wikiScope.canEdit"
      @close="wikiScope = null"
      @locate-file="() => {}"
    />
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Box, ChatDotSquare, Check, CircleCheck, CircleClose,
  Close, Collection, Delete, Document, Download, EditPen, Files, FolderAdd, Grid, List, Loading,
  Lock, PriceTag, QuestionFilled, Refresh, RefreshRight, Search, Tickets, Timer, Unlock, UploadFilled,
} from '@element-plus/icons-vue'
import IconButton from '../components/IconButton.vue'
import { useAuthStore } from '../stores/authStore'
import { useSystemConfigStore } from '../stores/systemConfigStore'
import {
  createKnowledgeBase,
  deleteKnowledgeBase,
  deleteKnowledgeFile,
  buildKnowledgeFileDownloadUrl,
  getKnowledgeBase,
  getKnowledgeBaseTags,
  getKnowledgeFileSlices,
  listKnowledgeBaseFiles,
  listKnowledgeBases,
  reparseKnowledgeBase,
  searchKnowledge,
  updateKnowledgeFile,
  updateKnowledgeBase,
  uploadKnowledgeFiles,
} from '../apis/knowledge/knowledgeApi'
import { downloadFileByUrl } from '@/utils/download'
import WikiBrowser from '@/components/WikiBrowser.vue'

defineProps({
  embedded: {
    type: Boolean,
    default: false,
  },
})

const router = useRouter()
const authStore = useAuthStore()
const systemConfigStore = useSystemConfigStore()
const systemInfo = computed(() => systemConfigStore.systemInfo)

const knowledgeBases = ref([])
const selectedKb = ref(null)
const KB_PAGE_SIZE = 100
const kbPage = ref(1)
const kbTotal = ref(0)
const selectedDetail = ref(null)
const selectedKbId = ref(null)
const kbFilter = ref('')
const directoryOpen = ref(false)
const searchQuery = ref('')
const searchResults = ref([])
const listLoading = ref(false)
const detailLoading = ref(false)
const searchLoading = ref(false)
const actionLoading = ref(false)
const isDragging = ref(false)
const fileInputRef = ref(null)
const dialogOpen = ref(false)
const dialogMode = ref('create')
const slicesDialogOpen = ref(false)
const slicesLoading = ref(false)
const activeSliceFile = ref(null)
const activeSlices = ref([])
const kbFiles = ref([])
const kbFileTotal = ref(0)
const channelOverviewFiles = ref([])
const channelOverviewTotal = ref(0)
const channelOverviewTags = ref([])
const channelOverviewLoading = ref(false)
const wikiScope = ref(null)
const activeChannelTag = ref(null)
const documentPage = ref(1)
const documentPageSize = ref(10)
let detailRefreshTimer = null
let detailRefreshToken = 0
const DETAIL_REFRESH_INTERVAL = 3000
const ACTIVE_FILE_STATUSES = new Set([0, 2])
const CHANNEL_OVERVIEW_PAGE_SIZE = 100
const kbForm = reactive({
  name: '',
  description: '',
  is_public: true,
})

const currentUser = computed(() => authStore.user)
const userInitial = computed(() => {
  const text = String(currentUser.value?.username || currentUser.value?.full_name || 'U')
  return text.charAt(0).toUpperCase()
})

const filteredKnowledgeBases = computed(() => {
  const keyword = kbFilter.value.trim().toLowerCase()
  if (!keyword) return knowledgeBases.value
  return knowledgeBases.value.filter((item) => {
    return [item.name, item.description].some((value) => String(value || '').toLowerCase().includes(keyword))
  })
})

const CHANNEL_KB_PREFIX = '[频道]'
const isChannelKb = (item) => String(item?.name || '').startsWith(CHANNEL_KB_PREFIX)
const channelKbName = (name) => String(name || '').replace(/^\[频道\]\s*/, '')
const KNOWLEDGE_TAG_LABELS = Object.freeze({
  conversation: '会话资料',
  migrated: '历史迁移',
  meeting: '会议资料',
  meeting_attachment: '会议附件',
  handover: '任务交接',
  task_summary: '任务复盘',
  '相关预案': '相关预案',
  '预案': '相关预案',
  '通话': '通话',
  '会议': '会议',
  '文书': '文书',
  '地图卡': '地图卡',
  '历史案例': '历史案例',
})

const directoryGroups = computed(() => {
  const items = filteredKnowledgeBases.value
  return [
    { label: '频道', icon: ChatDotSquare, items: items.filter(isChannelKb) },
    { label: '公开', icon: Unlock, items: items.filter(item => item.is_public && !isChannelKb(item)) },
    { label: '私有', icon: Lock, items: items.filter(item => !item.is_public && !isChannelKb(item)) },
  ].filter(group => group.items.length)
})
const kbTotalPages = computed(() => Math.max(1, Math.ceil(kbTotal.value / KB_PAGE_SIZE)))
const files = computed(() => kbFiles.value)
const documentTotal = computed(() => kbFileTotal.value)
const documentPageCount = computed(() => Math.max(1, Math.ceil(documentTotal.value / documentPageSize.value)))
const documentPageItems = computed(() => {
  const count = documentPageCount.value
  const current = documentPage.value
  const start = Math.max(1, Math.min(current - 2, count - 4))
  const end = Math.min(count, start + 4)
  return Array.from({ length: end - start + 1 }, (_, index) => start + index)
})
const isSelectedChannelKb = computed(() => isChannelKb(selectedDetail.value || selectedKb.value))
const statusBreakdown = computed(() =>
  extractStatusBreakdown(
    selectedDetail.value,
    isSelectedChannelKb.value && channelOverviewFiles.value.length ? channelOverviewFiles.value : kbFiles.value,
  ),
)
const isSelectedPublic = computed(() => Boolean(selectedDetail.value?.is_public ?? selectedKb.value?.is_public))
const activeChannelTagLabel = computed(() =>
  activeChannelTag.value ? KNOWLEDGE_TAG_LABELS[activeChannelTag.value] || '' : '',
)
const channelOverviewCards = computed(() => {
  return [
    { key: 'all', label: '全部', count: channelOverviewTotal.value, icon: Files, tag: null },
    ...channelOverviewTags.value.map((item, index) => ({
      key: `tag-${index}`,
      label: item.label,
      count: item.file_count,
      icon: PriceTag,
      tag: item.tag,
    })),
  ]
})

const getKnowledgeItemClasses = (kb) => [
  'group mb-2 flex w-full items-center rounded-lg border pr-1 transition',
  selectedKbId.value === kb.id
    ? 'border-[color-mix(in_srgb,var(--cm-brand-primary)_62%,transparent)] bg-[color-mix(in_srgb,var(--cm-brand-primary)_18%,transparent)]'
    : 'border-cm-default bg-cm-surface-muted hover:border-[color-mix(in_srgb,var(--cm-brand-primary)_62%,transparent)] hover:bg-[color-mix(in_srgb,var(--cm-brand-primary)_18%,transparent)]',
]

const statusCounts = computed(() => [
  { label: '已完成', count: statusBreakdown.value.completed, icon: CircleCheck, tone: 'text-cm-success' },
  { label: '处理中', count: statusBreakdown.value.processing, icon: Loading, tone: 'text-cm-info' },
  { label: '失败', count: statusBreakdown.value.failed, icon: CircleClose, tone: 'text-cm-danger' },
])

const getPaginationButtonClasses = (active = false) => [
  'h-[30px] min-w-8 cursor-pointer rounded-md border px-2.5 text-cm-accent transition disabled:cursor-not-allowed disabled:opacity-55',
  active
    ? 'border-cm-focus bg-[color-mix(in_srgb,var(--cm-brand-primary)_18%,transparent)] text-cm-heading'
    : 'border-cm-default bg-cm-surface hover:border-cm-focus hover:bg-[color-mix(in_srgb,var(--cm-brand-primary)_18%,transparent)] hover:text-cm-heading',
]

function extractStatusBreakdown(detail, fileItems = []) {
  const summary = detail?.status_breakdown || detail?.file_status_summary || detail?.status_summary
  if (summary && typeof summary === 'object') {
    return {
      completed: Number(summary.completed ?? summary.completed_count ?? 0),
      processing: Number(summary.processing ?? summary.processing_count ?? 0),
      failed: Number(summary.failed ?? summary.failed_count ?? 0),
    }
  }
  const fromDetail = {
    completed: Number(detail?.completed_count ?? detail?.completed ?? NaN),
    processing: Number(detail?.processing_count ?? detail?.processing ?? NaN),
    failed: Number(detail?.failed_count ?? detail?.failed ?? NaN),
  }
  if ([fromDetail.completed, fromDetail.processing, fromDetail.failed].every(Number.isFinite)) {
    return fromDetail
  }
  return buildStatusBreakdown(fileItems)
}

function extractKnowledgeFiles(detail) {
  const candidates = [
    detail?.files,
    detail?.items,
    detail?.results,
    detail?.data?.files,
    detail?.data?.items,
    detail?.files?.items,
    detail?.files?.results,
  ]
  return candidates.find(Array.isArray) || []
}

function buildStatusBreakdown(fileItems = []) {
  return fileItems.reduce(
    (result, file) => {
      const status = Number(file?.status)
      if (status === 1) result.completed += 1
      else if (ACTIVE_FILE_STATUSES.has(status)) result.processing += 1
      else if (status === -1) result.failed += 1
      return result
    },
    { completed: 0, processing: 0, failed: 0 },
  )
}

function hasActiveFiles(fileItems = kbFiles.value) {
  return fileItems.some((file) => ACTIVE_FILE_STATUSES.has(Number(file?.status)))
}

function syncKnowledgeBaseSummary(detail = selectedDetail.value) {
  if (!detail?.id) return
  const normalizedId = String(detail.id)
  const fileCount = Number(detail.file_count ?? extractKnowledgeFiles(detail).length ?? 0)
  const patch = {
    ...detail,
    file_count: Number.isFinite(fileCount) ? fileCount : 0,
  }
  knowledgeBases.value = knowledgeBases.value.map((item) => (String(item.id) === normalizedId ? { ...item, ...patch } : item))
  if (String(selectedKb.value?.id) === normalizedId) {
    selectedKb.value = { ...selectedKb.value, ...patch }
  }
}

function clearDetailRefreshTimer() {
  if (detailRefreshTimer) {
    clearTimeout(detailRefreshTimer)
    detailRefreshTimer = null
  }
}

function scheduleDetailRefresh() {
  clearDetailRefreshTimer()
  if (!selectedKbId.value) return
  if (statusBreakdown.value.processing <= 0 && !hasActiveFiles()) return
  const token = detailRefreshToken
  detailRefreshTimer = setTimeout(async () => {
    if (token !== detailRefreshToken || !selectedKbId.value) return
    await loadKnowledgeDetail(selectedKbId.value, { silent: true })
  }, DETAIL_REFRESH_INTERVAL)
}

async function refreshAll() {
  detailRefreshToken += 1
  clearDetailRefreshTimer()
  await loadKnowledgeBases()
  if (selectedKbId.value) {
    await loadKnowledgeDetail(selectedKbId.value)
  }
}

async function loadKnowledgeBases(page = kbPage.value) {
  listLoading.value = true
  try {
    const res = await listKnowledgeBases({ page, size: KB_PAGE_SIZE })
    const items = Array.isArray(res) ? res : res?.items || []
    knowledgeBases.value = items
    kbPage.value = page
    kbTotal.value = Array.isArray(res) ? items.length : Number(res?.total ?? items.length)
    const clamped = Math.min(page, kbTotalPages.value)
    if (clamped !== page) {
      await loadKnowledgeBases(clamped)
      return
    }
    const stillExists = items.some((item) => String(item.id) === String(selectedKbId.value))
    if (!stillExists && items.length) {
      await selectKnowledgeBase(items[0])
    }
  } catch (error) {
    ElMessage.error(error.message || '知识库列表加载失败')
  } finally {
    listLoading.value = false
  }
}

function changeKbPage(next) {
  const target = Math.min(Math.max(1, next), kbTotalPages.value)
  if (target === kbPage.value || listLoading.value) return
  loadKnowledgeBases(target)
}

async function selectKnowledgeBase(kb) {
  detailRefreshToken += 1
  clearDetailRefreshTimer()
  selectedKb.value = kb
  selectedKbId.value = kb.id
  documentPage.value = 1
  searchResults.value = []
  channelOverviewFiles.value = []
  channelOverviewTotal.value = 0
  channelOverviewTags.value = []
  activeChannelTag.value = null
  await loadKnowledgeDetail(kb.id)
}

async function selectChannelTag(tag) {
  const normalizedTag = tag == null ? null : String(tag).trim()
  if (activeChannelTag.value === normalizedTag || !selectedKbId.value) return
  activeChannelTag.value = normalizedTag
  documentPage.value = 1
  await loadKnowledgeFiles(selectedKbId.value, 1)
}

async function loadKnowledgeDetail(id, options = {}) {
  if (!id) return
  const token = detailRefreshToken
  const silent = Boolean(options.silent)
  if (!silent) detailLoading.value = true
  try {
    const detail = await getKnowledgeBase(id)
    if (String(selectedKbId.value) !== String(id) || token !== detailRefreshToken) return
    selectedDetail.value = detail
    syncKnowledgeBaseSummary(detail)
    const requestedPage = documentPage.value
    await loadKnowledgeFiles(id, requestedPage, { silent: true })
    if (isSelectedChannelKb.value) {
      await loadChannelOverview(id, { silent })
    }
    if (documentPage.value > documentPageCount.value) {
      documentPage.value = Math.max(1, documentPageCount.value)
      if (documentPage.value !== requestedPage) {
        await loadKnowledgeFiles(id, documentPage.value, { silent: true })
      }
    }
    scheduleDetailRefresh()
  } catch (error) {
    if (!silent) ElMessage.error(error.message || '知识库详情加载失败')
    else scheduleDetailRefresh()
  } finally {
    if (!silent) detailLoading.value = false
  }
}

async function loadChannelOverview(id, options = {}) {
  if (!id || !isSelectedChannelKb.value) return
  const token = detailRefreshToken
  if (!options.silent) channelOverviewLoading.value = true
  try {
    const [firstResponse, tagResponse] = await Promise.all([
      listKnowledgeBaseFiles(id, { page: 1, size: CHANNEL_OVERVIEW_PAGE_SIZE }),
      getKnowledgeBaseTags(id),
    ])
    const firstPage = normalizePageResponse(firstResponse, CHANNEL_OVERVIEW_PAGE_SIZE)
    const overviewPageSize = Math.max(1, firstPage.size || CHANNEL_OVERVIEW_PAGE_SIZE)
    const pageCount = Math.max(1, Math.ceil(firstPage.total / overviewPageSize))
    const remainingResponses = pageCount > 1
      ? await Promise.all(
          Array.from({ length: pageCount - 1 }, (_, index) =>
            listKnowledgeBaseFiles(id, { page: index + 2, size: overviewPageSize }),
          ),
        )
      : []
    if (String(selectedKbId.value) !== String(id) || token !== detailRefreshToken) return
    const allItems = [
      ...firstPage.items,
      ...remainingResponses.flatMap((response) => normalizePageResponse(response).items),
    ]
    const uniqueItems = Array.from(new Map(allItems.map((item, index) => [String(item?.id ?? `row-${index}`), item])).values())
    channelOverviewFiles.value = uniqueItems
    channelOverviewTotal.value = firstPage.total
    channelOverviewTags.value = normalizeKnowledgeTags(tagResponse)
  } catch (error) {
    if (!options.silent) ElMessage.error(error.message || '频道知识概览加载失败')
    channelOverviewFiles.value = [...kbFiles.value]
    channelOverviewTotal.value = documentTotal.value
    channelOverviewTags.value = []
  } finally {
    if (!options.silent) channelOverviewLoading.value = false
  }
}

function normalizeKnowledgeTags(response = {}) {
  const items = Array.isArray(response?.tags) ? response.tags : []
  return items
    .map((item) => ({
      tag: String(item?.tag || '').trim(),
      label: KNOWLEDGE_TAG_LABELS[String(item?.tag || '').trim()] || '',
      file_count: Math.max(0, Number(item?.file_count) || 0),
    }))
    .filter((item) => item.tag && item.label)
}

async function changeDocumentPage(page) {
  const nextPage = Math.min(Math.max(1, Number(page) || 1), documentPageCount.value)
  if (nextPage === documentPage.value) return
  documentPage.value = nextPage
  if (selectedKbId.value) {
    await loadKnowledgeFiles(selectedKbId.value, nextPage)
  }
}

function normalizePageResponse(response = {}, fallbackSize = documentPageSize.value) {
  if (Array.isArray(response)) {
    return { items: response, total: response.length, page: 1, size: response.length }
  }
  const candidates = [
    response?.items,
    response?.files,
    response?.results,
    response?.list,
    response?.data?.items,
    response?.data?.files,
    response?.data?.results,
    response?.data?.list,
  ]
  const items = candidates.find(Array.isArray) || []
  const total = Number(
    response?.total
      ?? response?.total_count
      ?? response?.totalCount
      ?? response?.count
      ?? response?.total_items
      ?? response?.totalItems
      ?? items.length,
  )
  return {
    items,
    total: Number.isFinite(total) ? total : items.length,
    page: Number(response?.page ?? response?.current_page ?? response?.currentPage ?? 1),
    size: Number(response?.size ?? response?.page_size ?? response?.pageSize ?? fallbackSize),
  }
}

async function loadKnowledgeFiles(id, page = 1, options = {}) {
  if (!id) return
  const token = detailRefreshToken
  try {
    const response = await listKnowledgeBaseFiles(id, {
      page,
      size: documentPageSize.value,
      ...(activeChannelTag.value ? { tag: activeChannelTag.value } : {}),
    })
    if (String(selectedKbId.value) !== String(id) || token !== detailRefreshToken) return
    const { items, total } = normalizePageResponse(response)
    kbFiles.value = items
    kbFileTotal.value = total
    syncKnowledgeBaseSummary({
      ...selectedDetail.value,
      id,
      file_count: total,
    })
  } catch (error) {
    if (!options.silent) ElMessage.error(error.message || '文档列表加载失败')
  }
}

async function runSearch() {
  const query = searchQuery.value.trim()
  if (!query || !selectedKbId.value || searchLoading.value) return
  searchLoading.value = true
  try {
    const data = await searchKnowledge({ query, kb_id: String(selectedKbId.value) })
    searchResults.value = Array.isArray(data?.results) ? data.results.slice(0, 8) : []
    if (!searchResults.value.length) ElMessage.info('未检索到相关内容')
  } catch (error) {
    ElMessage.error(error.message || '检索失败')
  } finally {
    searchLoading.value = false
  }
}

function clearSearchResults() {
  searchResults.value = []
}

function openCreateDialog() {
  dialogMode.value = 'create'
  kbForm.name = ''
  kbForm.description = ''
  kbForm.is_public = true
  dialogOpen.value = true
}

async function openEditDialog(kb = null) {
  if (kb && selectedKbId.value !== kb.id) {
    await selectKnowledgeBase(kb)
  }
  if (!selectedKbId.value) return
  dialogMode.value = 'edit'
  kbForm.name = selectedDetail.value?.name || selectedKb.value?.name || ''
  kbForm.description = selectedDetail.value?.description || selectedKb.value?.description || ''
  kbForm.is_public = Boolean(selectedDetail.value?.is_public ?? selectedKb.value?.is_public)
  dialogOpen.value = true
}

function closeDialog() {
  dialogOpen.value = false
}

async function submitKnowledgeBase() {
  actionLoading.value = true
  try {
    const payload = {
      name: kbForm.name.trim(),
      description: kbForm.description.trim(),
      is_public: kbForm.is_public,
      kb_type: 'analysis',
    }
    if (dialogMode.value === 'create') {
      const created = await createKnowledgeBase(payload)
      ElMessage.success('知识库已创建')
      closeDialog()
      await loadKnowledgeBases()
      await selectKnowledgeBase(created)
    } else {
      await updateKnowledgeBase(selectedKbId.value, payload)
      ElMessage.success('知识库已更新')
      closeDialog()
      await refreshAll()
    }
  } catch (error) {
    ElMessage.error(error.message || '保存失败')
  } finally {
    actionLoading.value = false
  }
}

async function removeKnowledgeBase(kb) {
  if (!kb?.id) return
  try {
    await ElMessageBox.confirm(`确定删除「${kb.name || '知识库'}」吗？`, '删除知识库', {
      type: 'warning',
      confirmButtonText: '删除',
      cancelButtonText: '取消',
    })
  } catch {
    return
  }

  actionLoading.value = true
  try {
    await deleteKnowledgeBase(kb.id)
    ElMessage.success('知识库已删除')
    if (selectedKbId.value === kb.id) {
      selectedKb.value = null
      selectedDetail.value = null
      selectedKbId.value = null
    }
    await loadKnowledgeBases()
  } catch (error) {
    ElMessage.error(error.message || '删除失败')
  } finally {
    actionLoading.value = false
  }
}

async function uploadFiles(fileList) {
  const picked = Array.from(fileList || [])
  if (!picked.length) return
  if (!selectedKbId.value) {
    ElMessage.warning('请先选择一个知识库')
    return
  }
  actionLoading.value = true
  try {
    await uploadKnowledgeFiles({
      files: picked,
      kbId: selectedKbId.value,
      isPublic: isSelectedPublic.value,
      immediateParse: true,
      sync: false,
    })
    ElMessage.success(`已提交 ${picked.length} 个文件`)
    await loadKnowledgeBases()
    documentPage.value = 1
    await loadKnowledgeDetail(selectedKbId.value)
  } catch (error) {
    ElMessage.error(error.message || '上传失败')
  } finally {
    actionLoading.value = false
    if (fileInputRef.value) fileInputRef.value.value = ''
  }
}

function handleDrop(event) {
  isDragging.value = false
  if (!actionLoading.value) uploadFiles(event.dataTransfer?.files)
}

function handleFilePicked(event) {
  uploadFiles(event.target.files)
}

async function removeFile(file) {
  try {
    await ElMessageBox.confirm(`确定删除「${cleanFilename(file.filename)}」吗？`, '删除文档', {
      type: 'warning',
      confirmButtonText: '删除',
      cancelButtonText: '取消',
    })
  } catch {
    return
  }
  try {
    await deleteKnowledgeFile(file.id)
    ElMessage.success('文档已删除')
    await loadKnowledgeBases()
    if (files.value.length === 1 && documentPage.value > 1) {
      documentPage.value -= 1
    }
    await loadKnowledgeDetail(selectedKbId.value)
  } catch (error) {
    ElMessage.error(error.message || '删除失败')
  }
}

function downloadFile(file) {
  if (!file?.id) return
  downloadFileByUrl(
    buildKnowledgeFileDownloadUrl(file.id),
    cleanFilename(file.filename),
  )
}

async function reparseFile(file) {
  if (!file?.id) return
  actionLoading.value = true
  try {
    await updateKnowledgeFile(file.id, {
      slice_type: file.slice_type,
    })
    ElMessage.success(`已提交重新解析：${cleanFilename(file.filename)}`)
    await loadKnowledgeBases()
    await loadKnowledgeDetail(selectedKbId.value)
  } catch (error) {
    ElMessage.error(error.message || '重新解析失败')
  } finally {
    actionLoading.value = false
  }
}

function extractSlices(payload) {
  if (Array.isArray(payload)) return payload
  const candidates = [
    payload?.slices,
    payload?.chunks,
    payload?.items,
    payload?.results,
    payload?.data?.slices,
    payload?.data?.chunks,
    payload?.data?.items,
    payload?.data?.results,
    payload?.file?.slices,
    payload?.file?.chunks,
    payload?.detail?.slices,
    payload?.detail?.chunks,
  ]
  return candidates.find(Array.isArray) || []
}

async function openSlicesDialog(file) {
  if (!file?.id) return
  activeSliceFile.value = file
  activeSlices.value = extractSlices(file)
  slicesDialogOpen.value = true
  slicesLoading.value = true
  try {
    const data = await getKnowledgeFileSlices(file.id)
    activeSlices.value = extractSlices(data)
  } catch (error) {
    ElMessage.error(error.message || '切片加载失败')
  } finally {
    slicesLoading.value = false
  }
}

function resetSlices() {
  activeSliceFile.value = null
  activeSlices.value = []
}

async function reparseSelected() {
  if (!selectedKbId.value) return
  actionLoading.value = true
  try {
    const data = await reparseKnowledgeBase(selectedKbId.value)
    ElMessage.success(`已提交解析：${data?.kb_count || 0} 个知识库，${data?.file_count || 0} 个文件`)
    await loadKnowledgeBases()
    await loadKnowledgeDetail(selectedKbId.value)
  } catch (error) {
    ElMessage.error(error.message || '重新解析失败')
  } finally {
    actionLoading.value = false
  }
}

function openWiki() {
  const kb = selectedDetail.value || selectedKb.value
  if (!kb?.id) {
    ElMessage.warning('请先选择一个知识库')
    return
  }
  wikiScope.value = {
    kbId: kb.id,
    title: '知识库 Wiki',
    subtitle: channelKbName(kb.name || ''),
    canEdit: true,
  }
}

function cleanFilename(filename) {
  const text = String(filename || '')
  return decodeURIComponent(text.split('/').pop() || text)
}

function formatSize(size) {
  const value = Number(size || 0)
  if (value >= 1024 * 1024) return `${(value / 1024 / 1024).toFixed(1)}MB`
  if (value >= 1024) return `${(value / 1024).toFixed(0)}KB`
  return `${value}B`
}

function statusMeta(status) {
  switch (Number(status)) {
    case 0:
      return { text: '待处理', color: 'text-cm-warning', icon: Timer }
    case 2:
      return { text: '处理中', color: 'text-cm-info', icon: Loading }
    case 1:
      return { text: '已完成', color: 'text-cm-success', icon: CircleCheck }
    case 3:
      return { text: '不解析', color: 'text-cm-warning', icon: Box }
    case -1:
      return { text: '处理失败', color: 'text-cm-danger', icon: CircleClose }
    default:
      return { text: '未知', color: 'text-cm-tertiary', icon: QuestionFilled }
  }
}

function stringifyLogValue(value) {
  if (value == null || value === '') return ''
  if (typeof value === 'string') return value
  try {
    return JSON.stringify(value, null, 2)
  } catch {
    return String(value)
  }
}

function getFailureLog(file) {
  if (Number(file?.status) !== -1) return ''
  const candidates = [
    file?.log,
    file?.parse_log,
    file?.process_log,
    file?.error_log,
    file?.error_message,
    file?.message,
    file?.error,
    file?.metadata?.log,
    file?.metadata?.parse_log,
    file?.metadata?.error_log,
    file?.metadata?.error_message,
    file?.metadata?.error,
  ]
  return candidates.map(stringifyLogValue).find(Boolean) || ''
}

function isFailedStatus(status) {
  return Number(status) === -1
}

function isCompletedStatus(status) {
  return Number(status) === 1
}

function failureLogTitle(file) {
  if (Number(file?.status) !== -1) return ''
  return getFailureLog(file) || '暂无处理日志'
}

function formatScore(score) {
  const value = Number(score || 0)
  return `${(value * 100).toFixed(1)}%`
}

onMounted(async () => {
  await authStore.ensureInitialized()
  await loadKnowledgeBases()
})

onUnmounted(() => {
  detailRefreshToken += 1
  clearDetailRefreshTimer()
})
</script>
