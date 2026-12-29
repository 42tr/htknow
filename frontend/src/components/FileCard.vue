<script setup>
import { ref, computed } from 'vue'
import { api } from '../api'
import { vMenu } from '../dialog'
import { confirmDialog, toast } from '../feedback'
import { wikiStatusInfo } from '../fileStatus'
import { archiveFormat } from '../archiveFormat'
import { sliceTypes } from '../store'
import ResourceIcon from './ResourceIcon.vue'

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

const statusInfo = computed(() => {
  const wiki = wikiStatusInfo(props.file)
  if (wiki) return wiki
  switch (props.file.status) {
    case 0:
      return {
        text: '待处理',
        color: 'bg-amber-100 text-amber-700',
        icon: '·',
      }
    case 2:
      return { text: '处理中', color: 'bg-blue-100 text-blue-700', icon: '·' }
    case 1:
      return {
        text: '已完成',
        color: 'bg-green-100 text-green-700',
        icon: '✓',
      }
    case 3:
      if (isStorageKb.value)
        return {
          text: '已保存',
          color: 'bg-slate-100 text-slate-600',
          icon: '✓',
        }
      return isArchive.value
        ? {
            text: '压缩文件',
            color: 'bg-purple-100 text-purple-700',
            icon: archiveLabel.value,
          }
        : { text: '不解析', color: 'bg-amber-100 text-amber-700', icon: '—' }
    case -1:
      return { text: '处理失败', color: 'bg-red-100 text-red-700', icon: '✗' }
    default:
      return { text: '未知', color: 'bg-slate-100 text-slate-700', icon: '?' }
  }
})

const publicInfo = computed(() => ({
  isPublic: props.file.is_public,
  text: props.file.is_public ? '公开' : '私有',
  color: props.file.is_public
    ? 'bg-green-50 text-green-600 border-green-200'
    : 'bg-slate-50 text-slate-500 border-slate-200',
}))

const sliceTypeLabel = computed(() => {
  if (isStorageKb.value) return '存储模式'
  const type = sliceTypes.value.find((t) => t.value === props.file.slice_type)
  return type ? type.label : props.file.slice_type || '智能切片'
})

const fileTags = computed(() => {
  if (!props.file.tags) return []
  try {
    return JSON.parse(props.file.tags)
  } catch {
    return []
  }
})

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
  const newPublic = !publicInfo.value.isPublic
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
          <ResourceIcon :type="isArchive ? 'archive' : 'file'" />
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
              class="px-2 py-0.5 text-[11px] bg-blue-50 text-blue-600 rounded-full border border-blue-100"
            >
              {{ tag }}
            </span>
          </div>
          <div v-if="(file.status === -1 && file.log) || file.wiki_error" class="mt-1.5 px-2.5 py-1.5 bg-red-50 rounded-md">
            <p class="text-xs text-red-600">{{ file.wiki_error || file.log }}</p>
          </div>
        </div>
      </div>

      <!-- Status & visibility -->
      <div class="flex flex-wrap items-center gap-1.5">
        <span :class="['px-2 py-0.5 text-xs rounded-full', statusInfo.color]">
          {{ statusInfo.icon }} {{ statusInfo.text }}
        </span>
        <span :class="['px-1.5 py-0.5 text-[11px] rounded-full border', publicInfo.color]">
          {{ publicInfo.text }}
        </span>
      </div>

      <!-- Slice type -->
      <div class="text-xs text-slate-500 truncate" :title="sliceTypeLabel">
        {{ sliceTypeLabel }}
      </div>

      <!-- Created time -->
      <div class="text-xs text-slate-400 tabular-nums whitespace-nowrap">
        {{ formatDate(file.created_at) }}
      </div>

      <!-- Actions -->
      <div class="file-row-actions justify-end">
        <button type="button" class="secondary-button" @click="emit('open-detail', file)">
          打开
        </button>
        <details v-menu class="action-menu">
          <summary aria-label="更多文件操作">•••</summary>
          <div class="action-menu-items" role="menu">
            <button type="button" role="menuitem" :disabled="updating" @click="handleTogglePublic">
              <svg v-if="publicInfo.isPublic" class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 15v2m-6 4h12a2 2 0 002-2v-6a2 2 0 00-2-2H6a2 2 0 00-2 2v6a2 2 0 002 2zm10-10V7a4 4 0 00-8 0v4h8z" />
              </svg>
              <svg v-else class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3.055 11H5a2 2 0 012 2v1a2 2 0 002 2 2 2 0 012 2v2.945M8 3.935V5.5A2.5 2.5 0 0010.5 8h.5a2 2 0 012 2 2 2 0 104 0 2 2 0 012-2h1.064M15 20.488V18a2 2 0 012-2h3.064M21 12a9 9 0 11-18 0 9 9 0 0118 0z" />
              </svg>
              <span>{{ publicInfo.isPublic ? '设置为私有' : '设置为公开' }}</span>
            </button>

            <button type="button" role="menuitem" @click="runMenuAction($event, 'open-tags')">
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 7h.01M7 3h5c.512 0 1.024.195 1.414.586l7 7a2 2 0 010 2.828l-7 7a2 2 0 01-2.828 0l-7-7A1.994 1.994 0 013 12V7a4 4 0 014-4z" />
              </svg>
              <span>管理标签</span>
            </button>

            <button
              v-if="file.status === 1 && !isStorageKb && !isArchive"
              type="button"
              role="menuitem"
              @click="runMenuAction($event, 'open-graph')"
            >
              <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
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
              <span>查看知识图谱</span>
            </button>

            <button
              v-if="file.status === 1 && !isStorageKb && !isArchive"
              type="button"
              role="menuitem"
              @click="runMenuAction($event, 'open-slices')"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16" />
              </svg>
              <span>查看与编辑切片</span>
            </button>

            <button
              v-if="isArchive"
              type="button"
              role="menuitem"
              @click="runMenuAction($event, 'open-archive')"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 19a2 2 0 01-2-2V7a2 2 0 012-2h4l2 2h4a2 2 0 012 2v1M5 19h14a2 2 0 002-2v-5a2 2 0 00-2-2H9a2 2 0 00-2 2v5a2 2 0 01-2 2z" />
              </svg>
              <span>查看压缩包内容</span>
            </button>

            <button
              v-if="!isStorageKb && !isArchive"
              type="button"
              role="menuitem"
              @click="runMenuAction($event, 'open-settings')"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z" />
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
              </svg>
              <span>修改切片方式</span>
            </button>

            <button
              type="button"
              role="menuitem"
              :disabled="file.status === 2"
              @click="runMenuAction($event, 'open-move')"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 7h5l2 2h11v8a2 2 0 01-2 2H3V7z" />
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 13h6m0 0l-2-2m2 2l-2 2" />
              </svg>
              <span>{{ file.status === 2 ? '处理中不可移动' : '移动到其他知识库' }}</span>
            </button>

            <button
              type="button"
              role="menuitem"
              :disabled="downloading"
              @click="handleDownload"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 3v12m0 0l4-4m-4 4l-4-4M4 17v2a2 2 0 002 2h12a2 2 0 002-2v-2" />
              </svg>
              <span>{{ downloading ? '下载中...' : '下载原文件' }}</span>
            </button>

            <button
              type="button"
              role="menuitem"
              class="danger-item"
              @click="handleDelete"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16" />
              </svg>
              <span>删除</span>
            </button>
          </div>
        </details>
      </div>
    </div>
  </div>
</template>
