<script setup>
import { Download, FileText, Folder, FolderOpen } from '@lucide/vue'
import IconButton from './IconButton.vue'
const props = defineProps({
  node: { type: Object, required: true },
  level: { type: Number, default: 0 },
  expandedDirs: { type: Object, required: true },
  downloading: { type: Object, required: true }
})

const emit = defineEmits(['toggle', 'download'])

const isExpanded = (path) => props.expandedDirs.has(path)

const sortedChildren = (node) => {
  const children = Object.values(node.children || {})
  return children.sort((a, b) => {
    if (a.isDir !== b.isDir) return a.isDir ? -1 : 1
    return a.name.localeCompare(b.name)
  })
}

const formatSize = (bytes) => {
  if (bytes == null) return '-'
  if (bytes < 1024) return bytes + ' B'
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + ' KB'
  if (bytes < 1024 * 1024 * 1024) return (bytes / (1024 * 1024)).toFixed(1) + ' MB'
  return (bytes / (1024 * 1024 * 1024)).toFixed(1) + ' GB'
}
</script>

<template>
  <div>
    <div
      v-for="child in sortedChildren(node)"
      :key="child.path"
    >
      <button
        v-if="child.isDir"
        type="button"
        class="archive-row flex w-full items-center gap-2 py-1.5 px-2 hover:bg-slate-50 rounded"
        :style="{ '--depth': level }"
        :aria-expanded="isExpanded(child.path)"
        @click="$emit('toggle', child.path)"
      >
        <component :is="isExpanded(child.path) ? FolderOpen : Folder" :size="16" class="text-amber-500 shrink-0" aria-hidden="true" />
        <span class="text-sm text-slate-700 truncate" :title="child.name">{{ child.name }}</span>
      </button>

      <div v-else class="archive-row flex items-center gap-2 py-1.5 px-2 hover:bg-slate-50 rounded" :style="{ '--depth': level }">
        <FileText :size="16" class="text-slate-500 shrink-0" aria-hidden="true" />
        <span class="text-sm text-slate-700 flex-1 truncate" :title="child.name">{{ child.name }}</span>
        <span class="text-xs text-slate-500">{{ formatSize(child.size) }}</span>
        <IconButton
          :icon="Download"
          :label="`下载 ${child.name}`"
          class="compact"
          :busy="downloading.has(child.path)"
          :disabled="downloading.has(child.path)"
          @click.stop="$emit('download', child.path)"
        />
      </div>

      <!-- 递归渲染子目录 -->
      <ArchiveTreeNode
        v-if="child.isDir && isExpanded(child.path)"
        :node="child"
        :level="level + 1"
        :expanded-dirs="expandedDirs"
        :downloading="downloading"
        @toggle="$emit('toggle', $event)"
        @download="$emit('download', $event)"
      />
    </div>
  </div>
</template>

<style scoped>
/* 缩进由 --depth 变量注入，等价于原内联 (level * 16 + 8)px */
.archive-row {
  padding-left: calc(var(--depth, 0) * 16px + 8px);
}
</style>
