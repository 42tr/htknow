<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  show: Boolean,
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
    subtitle="按目录层级浏览并选择目标知识库"
    size="md"
    @close="emit('close')"
  >
    <div class="p-6">
      <nav class="kb-breadcrumbs mb-4" aria-label="知识库层级">
        <button type="button" @click="navigate(null)">全部知识库</button>
        <template v-for="crumb in breadcrumbs" :key="crumb.id">
          <span class="kb-crumb-sep" aria-hidden="true">/</span>
          <button type="button" @click="navigate(crumb.id)">{{ crumb.name }}</button>
        </template>
      </nav>

      <p v-if="error" role="alert" class="inline-error">{{ error }}</p>

      <div class="min-h-48 max-h-96 overflow-y-auto border border-slate-100 rounded-xl">
        <div v-if="loading" class="text-center p-8 text-sm text-slate-500">加载中…</div>
        <ul v-else class="divide-y divide-slate-100">
          <li
            v-for="kb in childrenKbs"
            :key="kb.id"
            class="p-3 flex justify-between items-center gap-3 hover:bg-slate-50 group"
          >
            <div class="flex items-center gap-2 min-w-0">
              <span class="text-sm text-slate-700 truncate">{{ kb.name }}</span>
              <span
                :class="[
                  'px-2 py-0.5 text-xs rounded-full border shrink-0',
                  kb.kb_type === 'storage'
                    ? 'bg-amber-50 text-amber-600 border-amber-200'
                    : 'bg-indigo-50 text-indigo-600 border-indigo-200',
                ]"
              >
                {{ kb.kb_type === 'storage' ? '存储型' : '分析型' }}
              </span>
            </div>
            <div class="flex items-center gap-2 shrink-0">
              <button
                type="button"
                class="text-sm text-blue-600 hover:underline"
                @click="selectKb(kb)"
              >
                选择
              </button>
              <button
                type="button"
                class="text-sm text-slate-500 hover:text-slate-800 hover:underline"
                @click="navigate(kb.id)"
              >
                进入下级
              </button>
            </div>
          </li>
          <li
            v-if="!loading && childrenKbs.length === 0"
            class="text-center text-sm text-slate-400 p-8"
          >
            暂无子知识库
          </li>
        </ul>
      </div>
    </div>

    <template #footer>
      <button
        type="button"
        class="secondary-button w-full"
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
        选择当前范围：
        <strong class="font-semibold">{{
          currentParent
            ? breadcrumbs[breadcrumbs.length - 1]?.name || '根目录'
            : '不限知识库 / 不分配'
        }}</strong>
      </button>
    </template>
  </BaseModal>
</template>
