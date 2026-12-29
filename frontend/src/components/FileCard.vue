<script setup>
import { ref, computed } from 'vue'
import { api } from '../api'
import { vMenu } from '../dialog'
import { confirmDialog, toast } from '../feedback'
import { wikiStatusInfo } from '../fileStatus'
import { parseFileTags } from '../fileTags'
import { archiveFormat } from '../archiveFormat'
import { sliceTypes } from '../store'
import { Archive, BookOpen, CircleMinus, CircleX, Clock3, Download, Ellipsis, Eye, FileArchive, FileText, FolderInput, Globe, HardDrive, Layers, LoaderCircle, Lock, Network, Pilcrow, RefreshCw, Ruler, Settings2, Sparkles, Tags, Trash2 } from '@lucide/vue'
import IconButton from './IconButton.vue'
import IconLabel from './IconLabel.vue'
import FileStatusIcon from './FileStatusIcon.vue'

const props = defineProps({
  file: {
    type: Object,
    required: true,
  },
  kbType: {
    type: String,
    default: null,
  },
  highlighted: {
    type: Boolean,
    default: false,
  },
  flat: {
    type: Boolean,
    default: false,
  },
  selectable: {
    type: Boolean,
    default: false,
  },
  selected: {
    type: Boolean,
    default: false,
  },
})

const emit = defineEmits([
  'updated',
  'deleted',
  'toggle-select',
  'open-detail',
  'open-slices',
  'open-tags',
  'open-settings',
  'open-move',
  'open-graph',
  'open-archive',
])

const updating = ref(false)
const downloading = ref(false)

const isStorageKb = computed(() => props.kbType === 'storage')
const archiveLabel = computed(() => archiveFormat(props.file?.filename))
const isArchive = computed(() => !!archiveLabel.value)

const wikiStatus = computed(() => wikiStatusInfo(props.file))
const wikiIcons = { pending: Clock3, running: LoaderCircle, retrying: RefreshCw, failed: CircleX, skipped: CircleMinus }
const fileState = computed(() => ({
  0: 'pending', 2: 'processing', 1: 'completed', 3: 'skipped', '-1': 'failed',
})[props.file.status] || 'unknown')

const sliceIcons = { smart: Sparkles, fixed: Ruler, paragraph: Pilcrow }
const sliceTypeLabel = computed(() => {
  const type = sliceTypes.value.find((t) => t.value === props.file.slice_type)
  return type ? type.label : props.file.slice_type || '智能切片'
})

const fileTags = computed(() => parseFileTags(props.file.tags))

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

const closeMenu = (event) => {
  event?.currentTarget?.closest('details')?.removeAttribute('open')
}

const runMenuAction = (event, action) => {
  closeMenu(event)
  emit(action, props.file)
}

const handleDelete = async (event) => {
  closeMenu(event)
  const confirmed = await confirmDialog({
    title: '删除文件',
    message: `确定要删除「${props.file.filename}」吗？此操作无法撤销。`,
    confirmText: '删除',
    danger: true,
  })
  if (!confirmed) return

  try {
    await api.deleteFile(props.file.id)
    toast.success('文件已删除')
    emit('deleted')
  } catch (e) {
    toast.error('删除失败：' + e.message)
  }
}

const handleDownload = async (event) => {
  closeMenu(event)
  if (downloading.value) return
  downloading.value = true
  try {
    const blob = await api.downloadFile(props.file.id)
    const url = window.URL.createObjectURL(blob)
    const link = document.createElement('a')
    link.href = url
    link.download = props.file.filename || 'download'
    document.body.appendChild(link)
    link.click()
    link.remove()
    window.URL.revokeObjectURL(url)
  } catch (e) {
    toast.error('下载失败：' + (e?.message || '未知错误'))
  } finally {
    downloading.value = false
  }
}

const handleTogglePublic = async (event) => {
  closeMenu(event)
  const newPublic = !props.file.is_public
  const confirmed = await confirmDialog({
    title: '修改文件可见性',
    message: `确定要将「${props.file.filename}」设置为${newPublic ? '公开' : '私有'}吗？`,
    confirmText: '确认',
  })
  if (!confirmed) return

  updating.value = true
  try {
    await api.updateFile(props.file.id, { is_public: newPublic })
    toast.success(`已设为${newPublic ? '公开' : '私有'}`)
    emit('updated')
  } catch (e) {
    toast.error('更新失败：' + e.message)
  } finally {
    updating.value = false
  }
}
</script>

<template>
  <div
    :class="[
      'bg-white border transition-all duration-200',
      flat ? 'rounded-none border-x-0 border-t-0' : 'rounded-xl',
      highlighted
        ? 'border-blue-500 ring-4 ring-blue-100 shadow-md'
        : selected
          ? 'bg-blue-50/40 border-slate-200'
          : 'border-slate-200 hover:bg-slate-50/40',
    ]"
  >
    <div class="file-row-grid">
      <!-- Checkbox -->
      <div v-if="selectable" class="flex items-center justify-center">
        <input
          type="checkbox"
          :checked="selected"
          :aria-label="`选择文件 ${file.filename}`"
          class="h-4 w-4 rounded border-slate-300"
          @change="emit('toggle-select', file.id)"
        />
      </div>
      <div v-else class="w-0" aria-hidden="true"></div>

      <!-- Name, icon, tags & error -->
      <div class="file-identity flex items-start gap-3 min-w-0 flex-1">
        <div
          class="file-resource-icon flex h-9 w-9 shrink-0 items-center justify-center rounded-lg"
        >
          <component :is="isArchive ? FileArchive : FileText" aria-hidden="true" />
        </div>
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <button
              type="button"
              class="file-name-button text-sm"
              :title="file.filename"
              @click="emit('open-detail', file)"
            >
              {{ file.filename }}
            </button>
          </div>
          <div v-if="fileTags.length > 0" class="flex items-center gap-1.5 mt-1.5 flex-wrap">
            <span
              v-for="tag in fileTags"
              :key="tag"
              :title="tag"
              class="truncate max-w-full px-2 py-0.5 text-[11px] bg-blue-50 text-blue-600 rounded-full border border-blue-100"
            >
              {{ tag }}
            </span>
          </div>
          <div v-if="(file.status === -1 && file.log) || file.wiki_error" class="mt-1.5 px-2.5 py-1.5 bg-red-50 rounded-md">
            <p class="line-clamp-2 text-xs text-red-600 [overflow-wrap:anywhere]" :title="file.wiki_error || file.log">{{ file.wiki_error || file.log }}</p>
          </div>
        </div>
      </div>

      <div class="file-row-meta">
        <!-- Status & visibility -->
        <div class="flex flex-wrap items-center gap-2 text-slate-500">
          <IconLabel
            v-if="wikiStatus"
            :icon="BookOpen"
            :label="wikiStatus.text"
            :class="['px-1.5 py-1 text-xs rounded-lg tabular-nums', wikiStatus.color]"
          >
            <span v-if="wikiStatus.percent != null" aria-hidden="true">{{ wikiStatus.percent }}%</span>
            <component v-else :is="wikiIcons[file.wiki_status]" :size="14" aria-hidden="true" />
          </IconLabel>
          <IconLabel v-else-if="file.status === 3 && isStorageKb" :icon="HardDrive" label="已保存" />
          <IconLabel v-else-if="file.status === 3 && isArchive" :icon="Archive" :label="archiveLabel + ' 压缩文件'" />
          <FileStatusIcon v-else :state="fileState" />
          <IconLabel :icon="file.is_public ? Globe : Lock" :label="file.is_public ? '公开' : '私有'" />
        </div>

        <!-- Slice type -->
        <div v-if="isStorageKb || (isArchive && file.status === 3)" aria-hidden="true" class="max-[980px]:hidden"></div>
        <IconLabel
          v-else-if="sliceIcons[file.slice_type || 'smart']"
          :icon="sliceIcons[file.slice_type || 'smart']"
          :label="sliceTypeLabel"
          class="text-slate-500"
        />
        <span v-else class="text-xs text-slate-500 truncate" :title="sliceTypeLabel">{{ sliceTypeLabel }}</span>

        <!-- Created time -->
        <div class="text-xs text-slate-400 tabular-nums whitespace-nowrap">
          {{ formatDate(file.created_at) }}
        </div>
      </div>

      <!-- Actions -->
      <div class="file-row-actions justify-end">
        <IconButton :icon="Eye" label="打开文件" class="compact" @click="emit('open-detail', file)" />
        <details v-menu class="action-menu">
          <summary aria-label="更多文件操作" title="更多文件操作"><Ellipsis :size="18" aria-hidden="true" /></summary>
          <div class="action-menu-items" role="menu">
            <button type="button" role="menuitem" :disabled="updating" @click="handleTogglePublic">
              <component :is="file.is_public ? Lock : Globe" aria-hidden="true" />
              {{ file.is_public ? '设为私有' : '设为公开' }}
            </button>
            <button type="button" role="menuitem" @click="runMenuAction($event, 'open-tags')">
              <Tags aria-hidden="true" /> 标签
            </button>
            <template v-if="file.status === 1 && !isStorageKb && !isArchive">
              <button type="button" role="menuitem" @click="runMenuAction($event, 'open-graph')">
                <Network aria-hidden="true" /> 知识图谱
              </button>
              <button type="button" role="menuitem" @click="runMenuAction($event, 'open-slices')">
                <Layers aria-hidden="true" /> 文件切片
              </button>
            </template>
            <button v-if="isArchive" type="button" role="menuitem" @click="runMenuAction($event, 'open-archive')">
              <FileArchive aria-hidden="true" /> 压缩包
            </button>
            <button v-if="!isStorageKb && !isArchive" type="button" role="menuitem" @click="runMenuAction($event, 'open-settings')">
              <Settings2 aria-hidden="true" /> 切片方式
            </button>
            <button
              type="button" role="menuitem" :disabled="file.status === 2"
              :title="file.status === 2 ? '处理中不可移动' : undefined"
              @click="runMenuAction($event, 'open-move')"
            >
              <FolderInput aria-hidden="true" /> 移动
            </button>
            <button type="button" role="menuitem" :disabled="downloading" @click="handleDownload">
              <Download aria-hidden="true" /> 下载
            </button>
            <button type="button" role="menuitem" class="danger-item" @click="handleDelete">
              <Trash2 aria-hidden="true" /> 删除
            </button>
          </div>
        </details>
      </div>
    </div>
  </div>
</template>
