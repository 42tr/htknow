<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import { Check, ChevronRight, Folder, HardDrive, House, LoaderCircle } from '@lucide/vue'
import IconButton from './IconButton.vue'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  show: Boolean,
  selectedId: { type: [Number, String], default: null },
  rootLabel: { type: String, default: '待归类文件' },
})
const emit = defineEmits(['close', 'select'])

const currentParent = ref(null)
const breadcrumbs = ref([])
const childrenKbs = ref([])
const loading = ref(false)
const error = ref('')
const currentKbInfo = ref(null)

const loadPath = async (kbId) => {
  if (!kbId) {
    breadcrumbs.value = []
    currentKbInfo.value = null
    return null
  }
  try {
    const data = await api.getKnowledgeBase(kbId)
    breadcrumbs.value = [...(data.path || []), { id: data.id, name: data.name }]
    currentKbInfo.value = data
    return data
  } catch (e) {
    error.value = e?.message || '加载知识库路径失败'
    currentKbInfo.value = null
  }
  return null
}

const loadChildren = async (parentId) => {
  loading.value = true
  error.value = ''
  currentParent.value = parentId
  if (parentId) {
    await loadPath(parentId)
  } else {
    breadcrumbs.value = []
    currentKbInfo.value = null
  }

  try {
    const data = await api.getKnowledgeBases(parentId)
    childrenKbs.value = data.items || []
  } catch (e) {
    error.value = e?.message || '加载知识库列表失败'
  } finally {
    loading.value = false
  }
}

const selectKb = (kb) => {
  emit('select', kb)
  emit('close')
}

const navigate = (kbId) => {
  loadChildren(kbId)
}

watch(
  () => props.show,
  (visible) => {
    if (visible) loadChildren(null)
  },
  { immediate: true },
)
</script>

<template>
  <BaseModal
    :show="show"
    title="选择知识库"
    size="md"
    @close="emit('close')"
  >
    <div class="p-6">
      <nav class="kb-breadcrumbs mb-4" aria-label="知识库层级">
        <IconButton :icon="House" class="compact" label="全部知识库" @click="navigate(null)" />
        <template v-for="crumb in breadcrumbs" :key="crumb.id">
          <span class="kb-crumb-sep" aria-hidden="true">/</span>
          <button type="button" @click="navigate(crumb.id)">{{ crumb.name }}</button>
        </template>
      </nav>

      <p v-if="error" role="alert" class="inline-error">{{ error }}</p>

      <div class="min-h-48 max-h-96 overflow-y-auto border border-slate-100 rounded-xl">
        <div v-if="loading" class="flex justify-center p-8" role="status" aria-label="加载中"><LoaderCircle class="animate-spin" aria-hidden="true" /></div>
        <ul v-else class="divide-y divide-slate-100">
          <li
            v-for="kb in childrenKbs"
            :key="kb.id"
            class="p-3 flex justify-between items-center gap-3 hover:bg-slate-50 group"
          >
            <button
              type="button"
              class="flex items-center gap-2 min-w-0 flex-1 text-sm text-slate-700 text-left hover:text-blue-600"
              :aria-label="`选择 ${kb.name}`"
              :aria-current="selectedId === kb.id ? 'true' : undefined"
              @click="selectKb(kb)"
            >
              <span :title="kb.kb_type === 'storage' ? '存储型' : '分析型'" class="shrink-0">
                <component :is="kb.kb_type === 'storage' ? HardDrive : Folder" :size="18" aria-hidden="true" />
              </span>
              <span class="truncate" :title="kb.name">{{ kb.name }}</span>
              <Check v-if="selectedId === kb.id" :size="17" class="ml-auto shrink-0 text-blue-600" aria-hidden="true" />
            </button>
            <IconButton
              v-if="kb.children_kb_count !== 0"
              :icon="ChevronRight"
              :label="`进入 ${kb.name} 的子知识库`"
              @click="navigate(kb.id)"
            />
          </li>
          <li
            v-if="!loading && childrenKbs.length === 0"
            class="text-center text-sm text-slate-400 p-8"
          >
            {{ currentParent ? '暂无子知识库' : '暂无知识库' }}
          </li>
        </ul>
      </div>
    </div>

    <template #footer>
      <button
        type="button"
        class="secondary-button w-full"
        :disabled="loading"
        @click="
          selectKb(
            currentParent
              ? {
                  id: currentParent,
                  name: breadcrumbs[breadcrumbs.length - 1]?.name || '根目录',
                  kb_type: currentKbInfo?.kb_type,
                }
              : null,
          )
        "
      >
        <Check v-if="selectedId === currentParent" :size="18" aria-hidden="true" />
        <Folder v-else :size="18" aria-hidden="true" />
        <strong class="truncate">{{
          currentParent
            ? breadcrumbs[breadcrumbs.length - 1]?.name || '根目录'
            : rootLabel
        }}</strong>
      </button>
    </template>
  </BaseModal>
</template>
