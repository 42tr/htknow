<script setup>
import { LoaderCircle, LockKeyhole, LockKeyholeOpen, RefreshCw } from '@lucide/vue'
import IconButton from './IconButton.vue'
import { ref, computed, watch } from 'vue'
import { api } from '../api'
import { archiveFormat } from '../archiveFormat'
import { toast } from '../feedback'
import ArchiveTreeNode from './ArchiveTreeNode.vue'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  file: {
    type: Object,
    required: true,
  },
})

const emit = defineEmits(['close'])

const loading = ref(false)
const entries = ref([])
const needsPassword = ref(false)
const password = ref('')
const error = ref('')
const downloading = ref(new Set())
const expandedDirs = ref(new Set())
const pendingDownloadPath = ref('')

const isPasswordError = (msg) => {
  if (!msg) return false
  const lower = msg.toLowerCase()
  return (
    lower.includes('密码') ||
    lower.includes('password protected') ||
    lower.includes('password required')
  )
}

const archiveLabel = computed(() => archiveFormat(props.file?.filename))
const isArchive = computed(() => !!archiveLabel.value)

const fileTree = computed(() => {
  const root = { name: '', children: {}, isDir: true, path: '' }

  for (const entry of entries.value) {
    const parts = entry.entry_path.split('/')
    let current = root
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i]
      if (!part) continue
      const isLast = i === parts.length - 1
      const isDir = isLast ? entry.is_directory : true
      const fullPath = parts.slice(0, i + 1).join('/')

      if (!current.children[part]) {
        current.children[part] = {
          name: part,
          children: {},
          isDir,
          path: fullPath,
          size: isLast && !isDir ? entry.size : null,
          entry,
        }
      }
      current = current.children[part]
    }
  }

  return root
})

const toggleDir = (path) => {
  if (expandedDirs.value.has(path)) expandedDirs.value.delete(path)
  else expandedDirs.value.add(path)
}

const loadEntries = async () => {
  loading.value = true
  error.value = ''
  try {
    const data = await api.getArchiveEntries(props.file.id)
    entries.value = data
    needsPassword.value = false
    if (entries.value.length === 0) {
      await extractArchive()
    }
  } catch (e) {
    error.value = e.message || '加载失败'
  } finally {
    loading.value = false
  }
}

const extractArchive = async () => {
  loading.value = true
  error.value = ''
  try {
    const result = await api.extractArchive(props.file.id, password.value || null)
    if (result.needs_password) {
      needsPassword.value = true
      entries.value = []
    } else {
      needsPassword.value = false
      entries.value = result.entries || []
      for (const entry of entries.value) {
        const parts = entry.entry_path.split('/')
        if (parts.length > 1) expandedDirs.value.add(parts[0])
      }
      const pendingPath = pendingDownloadPath.value
      if (pendingPath) {
        pendingDownloadPath.value = ''
        await downloadEntry(pendingPath)
      }
    }
  } catch (e) {
    if (isPasswordError(e.message)) {
      needsPassword.value = true
      entries.value = []
      error.value = e.message || '请输入解压密码'
    } else {
      error.value = e.message || '解压失败'
    }
  } finally {
    loading.value = false
  }
}

const handlePasswordSubmit = async () => {
  if (!password.value.trim()) {
    error.value = '请输入密码'
    return
  }
  await extractArchive()
}

const downloadEntry = async (path) => {
  if (downloading.value.has(path)) return
  downloading.value.add(path)
  try {
    const blob = await api.downloadArchiveEntry(props.file.id, path)
    const url = window.URL.createObjectURL(blob)
    const link = document.createElement('a')
    const filename = path.split('/').pop() || 'download'
    link.href = url
    link.download = filename
    document.body.appendChild(link)
    link.click()
    link.remove()
    window.URL.revokeObjectURL(url)
    pendingDownloadPath.value = ''
  } catch (e) {
    if (isPasswordError(e.message)) {
      pendingDownloadPath.value = path
      needsPassword.value = true
      entries.value = []
      error.value = e.message || '压缩文件已加密，请输入密码后下载'
    } else {
      toast.error('下载失败：' + (e?.message || '未知错误'))
    }
  } finally {
    downloading.value.delete(path)
  }
}

watch(
  () => props.file,
  () => {
    if (isArchive.value) loadEntries()
  },
  { immediate: true },
)
</script>

<template>
  <BaseModal
    :title="`压缩包${archiveLabel ? ` (${archiveLabel})` : ''}`"
    :subtitle="file.filename"
    size="lg"
    @close="emit('close')"
  >
    <div class="p-5">
      <div v-if="loading" class="flex justify-center py-12" role="status" :aria-label="needsPassword ? '解压中' : '加载中'">
        <LoaderCircle class="animate-spin" aria-hidden="true" />
      </div>

      <div v-else-if="needsPassword" class="py-8 px-4">
        <LockKeyhole class="mx-auto mb-4 text-slate-500" aria-label="压缩文件已加密" />
        <div class="max-w-xs mx-auto">
          <p v-if="pendingDownloadPath" class="mb-2 text-sm text-blue-600 text-center">{{ pendingDownloadPath.split('/').pop() }}</p>
          <form class="flex items-center gap-2" @submit.prevent="handlePasswordSubmit">
            <input
              v-model="password"
              type="password"
              aria-label="解压密码"
              placeholder="解压密码"
              class="w-full px-4 py-2.5 border border-slate-200 rounded-xl text-sm"
            />
            <IconButton :icon="LockKeyholeOpen" label="确认解压" type="submit" class="primary-button" />
          </form>
          <p v-if="error" role="alert" class="mt-2 text-sm text-red-600 text-center">{{ error }}</p>
        </div>
      </div>

      <div v-else-if="error" class="py-8 text-center">
        <p class="text-red-600 text-sm">{{ error }}</p>
        <IconButton :icon="RefreshCw" class="secondary-button mt-4" label="重试" @click="extractArchive" />
      </div>

      <div v-else-if="entries.length > 0">
        <div class="mb-2 px-2 text-xs text-slate-400 flex items-center justify-between">
          <span>{{ entries.filter((e) => !e.is_directory).length }} 个文件</span>
          <IconButton :icon="RefreshCw" class="compact" label="重新解压" @click="extractArchive" />
        </div>
        <div class="border border-slate-100 rounded-xl overflow-hidden">
          <ArchiveTreeNode
            :node="fileTree"
            :level="0"
            :expanded-dirs="expandedDirs"
            :downloading="downloading"
            @toggle="toggleDir"
            @download="downloadEntry"
          />
        </div>
      </div>

      <div v-else class="empty-state">
        压缩包为空
      </div>
    </div>
  </BaseModal>
</template>
