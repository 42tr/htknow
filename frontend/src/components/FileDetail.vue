<script setup>
import { computed, ref, watch, onBeforeUnmount } from 'vue'
import { api } from '../api'
import { fileStatusText } from '../fileStatus'
import { parseFileTags } from '../fileTags'
import { AlignLeft, ChevronLeft, ChevronRight, Download, ExternalLink, FileText, Info, LoaderCircle, LocateFixed, Network, Pencil, RefreshCw, X } from '@lucide/vue'
import IconButton from './IconButton.vue'
import GraphVisualization from './GraphVisualization.vue'
import FileSlices from './FileSlices.vue'
const props = defineProps({
  file: { type: Object, required: true },
  sliceId: { default: null },
  position: { type: Number, default: 0 },
  total: { type: Number, default: 0 },
  hasPrevious: Boolean,
  hasNext: Boolean,
})
const emit = defineEmits(['close', 'previous', 'next'])
const tab = ref('preview')
const tabs = [
  { id: 'preview', label: '原文', icon: FileText },
  { id: 'content', label: '内容段落', icon: AlignLeft },
  { id: 'graph', label: '关联知识', icon: Network },
  { id: 'info', label: '文件信息', icon: Info },
]
const slices = ref([])
const selected = ref(null)
const loading = ref(false)
const error = ref('')
const blobUrl = ref('')
const editing = ref(false)
let request = 0
const fileTags = computed(() => parseFileTags(props.file.tags))
const filename = computed(() => props.file.filename || '未命名文件')
const office = computed(() =>
  /\.(pdf|docx?|pptx?|xlsx?)$/i.test(filename.value),
)
const image = computed(() =>
  /\.(png|jpe?g|gif|webp|bmp)$/i.test(filename.value),
)
const viewer = computed(() => {
  if (!office.value || selected.value == null) return ''
  const page = /\.xlsx?$/i.test(filename.value)
    ? 'excel-viewer'
    : 'pdf-highlight'
  return `/${page}.html?${new URLSearchParams({ file_id: props.file.id, slice_id: selected.value })}`
})
const release = () => {
  if (blobUrl.value) URL.revokeObjectURL(blobUrl.value)
  blobUrl.value = ''
}
const load = async () => {
  const id = ++request
  release()
  error.value = ''
  slices.value = []
  selected.value = props.sliceId
  loading.value = true
  try {
    if (image.value) {
      const blob = await api.downloadFile(props.file.id)
      if (id === request) blobUrl.value = URL.createObjectURL(blob)
    } else if (props.file.status === 1 || props.sliceId != null) {
      const data = await api.getFileSlices(props.file.id)
      if (id === request) {
        slices.value = data
        selected.value = props.sliceId ?? data[0]?.id ?? null
      }
    }
  } catch (e) {
    if (id === request) error.value = e.message
  } finally {
    if (id === request) loading.value = false
  }
}
watch(
  () => [props.file.id, props.sliceId],
  () => {
    tab.value = 'preview'
    load()
  },
  { immediate: true },
)
const download = async () => {
  try {
    const blob = await api.downloadFile(props.file.id)
    const url = URL.createObjectURL(blob)
    const link = document.createElement('a')
    link.href = url
    link.download = filename.value
    link.click()
    setTimeout(() => URL.revokeObjectURL(url), 1000)
  } catch (e) {
    error.value = e.message
  }
}
onBeforeUnmount(() => {
  request++
  release()
})
</script>
<template>
  <aside class="file-detail" aria-label="文件详情">
    <div class="panel-heading">
      <div>
        <h2 :title="filename">{{ filename }}</h2>
      </div>
      <div class="detail-navigation">
        <span v-if="total">{{ position }} / {{ total }}</span>
        <IconButton v-if="total" :icon="ChevronLeft" label="上一条结果" :disabled="!hasPrevious" @click="emit('previous')" />
        <IconButton v-if="total" :icon="ChevronRight" label="下一条结果" :disabled="!hasNext" @click="emit('next')" />
        <IconButton :icon="X" label="关闭文件详情" @click="emit('close')" />
      </div>
    </div>
    <div class="detail-tabs" role="group" aria-label="文件视图">
      <IconButton
        v-for="item in tabs"
        :key="item.id"
        :icon="item.icon"
        :label="item.label"
        :aria-pressed="tab === item.id"
        @click="tab = item.id"
      />
    </div>
    <div v-if="error" role="alert" class="inline-error">
      {{ error }} <IconButton :icon="RefreshCw" label="重试" @click="load" />
    </div>
    <div v-if="loading" class="empty-state" role="status" aria-label="加载文档">
      <LoaderCircle class="mx-auto animate-spin" aria-hidden="true" />
    </div>
    <template v-else-if="tab === 'preview'">
      <div class="preview-toolbar">
        <select v-if="slices.length" v-model="selected" aria-label="定位段落">
          <option v-for="(slice, index) in slices" :key="slice.id" :value="slice.id">段落 {{ index + 1 }}</option>
        </select>
        <a v-if="viewer" class="icon-button" :href="viewer" target="_blank" rel="noopener" title="独立窗口打开" aria-label="独立窗口打开">
          <ExternalLink aria-hidden="true" />
        </a>
        <IconButton :icon="Download" label="下载" @click="download" />
      </div>
      <iframe
        v-if="viewer"
        :key="viewer"
        :src="viewer"
        title="文档原文预览"
        class="document-frame"
      ></iframe>
      <img
        v-else-if="image && blobUrl"
        :src="blobUrl"
        :alt="filename"
        class="document-image"
      />
      <div v-else class="empty-state">
        <h3>暂无预览</h3>
        <IconButton v-if="slices.length" :icon="AlignLeft" class="secondary-button" label="查看内容段落" @click="tab = 'content'" />
      </div>
    </template>
    <div v-else-if="tab === 'content'" class="detail-content">
      <div v-if="slices.length" class="preview-toolbar">
        <span>{{ slices.length }} 段</span>
        <IconButton :icon="Pencil" class="ml-auto" label="编辑段落" @click="editing = true" />
      </div>
      <div v-else class="empty-state">暂无段落</div>
      <article
        v-for="(slice, index) in slices"
        :key="slice.id"
        class="slice-entry"
      >
        <button
          class="inline-flex items-center gap-1"
          :aria-label="`定位段落 ${index + 1}`"
          title="定位原文"
          @click="selected = slice.id; tab = 'preview'"
        >
          #{{ index + 1 }} <LocateFixed v-if="office" :size="15" aria-hidden="true" />
        </button>
        <p>{{ slice.content }}</p>
      </article>
    </div>
    <div v-else-if="tab === 'graph'" class="detail-content">
      <GraphVisualization v-if="file.status === 1" :file-id="file.id" />
      <div v-else class="empty-state">文件尚未处理完成</div>
    </div>
    <dl v-else class="file-metadata">
      <dt>文件名</dt>
      <dd>{{ filename }}</dd>
      <template v-if="fileTags.length">
        <dt>标签</dt>
        <dd>{{ fileTags.join('、') }}</dd>
      </template>
      <dt>处理状态</dt>
      <dd>
        {{ fileStatusText(file) }}
      </dd>
      <template v-if="file.wiki_error">
        <dt>Wiki 错误</dt>
        <dd>{{ file.wiki_error }}</dd>
      </template>
      <dt>可见性</dt>
      <dd>{{ file.is_public ? '公开' : '私有' }}</dd>
      <dt>切片方式</dt>
      <dd>{{ file.slice_type || '—' }}</dd>
      <dt>上传时间</dt>
      <dd>
        {{
          file.created_at
            ? new Date(file.created_at * 1000).toLocaleString('zh-CN')
            : '—'
        }}
      </dd>
      <template v-if="file.log"
        ><dt>处理记录</dt>
        <dd class="break-all">{{ file.log }}</dd></template
      >
    </dl>
    <FileSlices
      v-if="editing"
      :file="file"
      @close="
        () => {
          editing = false
          load()
        }
      "
    />
  </aside>
</template>
