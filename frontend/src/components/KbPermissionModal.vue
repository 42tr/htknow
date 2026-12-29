<script setup>
import { LoaderCircle, UserMinus, UserPlus } from '@lucide/vue'
import IconButton from './IconButton.vue'
import { ref, watch } from 'vue'
import { api } from '../api'
import { confirmDialog, toast } from '../feedback'
import BaseModal from './BaseModal.vue'

const props = defineProps({
  kb: {
    type: Object,
    required: true,
  },
  show: {
    type: Boolean,
    default: false,
  },
})

const emit = defineEmits(['close'])

const permissions = ref([])
const loading = ref(false)
const saving = ref(false)
const error = ref('')

const newUserId = ref('')
const newPermission = ref('viewer')

const permissionOptions = [
  { value: 'viewer', label: '只读', desc: '可查看、搜索、下载' },
  { value: 'editor', label: '可写', desc: '可上传文件、重新解析' },
  { value: 'admin', label: '管理员', desc: '可修改属性、删除、管理权限' },
]

const permissionLabel = (perm) => {
  const opt = permissionOptions.find((o) => o.value === perm)
  return opt ? opt.label : perm
}

const loadPermissions = async () => {
  if (!props.kb?.id) return
  loading.value = true
  error.value = ''
  try {
    permissions.value = await api.getKbPermissions(props.kb.id)
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}

const addPermission = async () => {
  if (!newUserId.value.trim()) {
    error.value = '请输入用户 ID'
    return
  }
  saving.value = true
  error.value = ''
  try {
    const uid = newUserId.value.trim()
    await api.addKbPermission(props.kb.id, uid, newPermission.value)
    newUserId.value = ''
    newPermission.value = 'viewer'
    toast.success(`已添加成员「${uid}」`)
    await loadPermissions()
  } catch (e) {
    error.value = e.message
  } finally {
    saving.value = false
  }
}

const removePermission = async (userId) => {
  const confirmed = await confirmDialog({
    title: '移除成员权限',
    message: `确定要移除用户「${userId}」对「${props.kb.name}」的访问权限吗？`,
    confirmText: '移除',
    danger: true,
  })
  if (!confirmed) return
  try {
    await api.removeKbPermission(props.kb.id, userId)
    toast.success(`已移除「${userId}」的权限`)
    await loadPermissions()
  } catch (e) {
    error.value = e.message
  }
}

watch(
  () => props.show,
  (val) => {
    if (val) loadPermissions()
  },
)
</script>

<template>
  <BaseModal
    :show="show"
    :title="`「${kb.name || '知识库'}」权限管理`"
    size="md"
    @close="emit('close')"
  >
    <div class="p-6 space-y-4">
      <p v-if="kb.user_id" class="text-sm text-slate-500 break-all">
        创建者 <span class="font-medium text-slate-700">{{ kb.user_id }}</span>
        <span class="ml-2 px-2 py-0.5 text-xs rounded-full bg-purple-50 text-purple-600 border border-purple-200">
          管理员
        </span>
      </p>

      <div class="bg-slate-50 rounded-xl p-4">
        <div class="flex flex-wrap sm:flex-nowrap gap-2">
          <input
            v-model="newUserId"
            type="text"
            aria-label="用户 ID"
            placeholder="用户 ID"
            class="flex-1 min-w-[140px] px-3 py-2 bg-white border border-slate-200 rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
            @keyup.enter="addPermission"
          />
          <select
            v-model="newPermission"
            aria-label="权限级别"
            class="px-3 py-2 bg-white border border-slate-200 rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
          >
            <option v-for="opt in permissionOptions" :key="opt.value" :value="opt.value">
              {{ opt.label }}
            </option>
          </select>
          <IconButton :icon="UserPlus" label="添加成员" class="primary-button" :disabled="saving" :busy="saving" @click="addPermission" />
        </div>
      </div>

      <p v-if="error" role="alert" class="inline-error">{{ error }}</p>

      <div class="max-h-64 overflow-y-auto">
        <div v-if="loading" role="status" aria-label="加载中" class="py-6"><LoaderCircle class="animate-spin mx-auto" aria-hidden="true" /></div>
        <div v-else-if="permissions.length === 0" class="text-center py-6 text-sm text-slate-400">
          暂无其他成员
        </div>
        <div v-else class="space-y-2">
          <div
            v-for="perm in permissions"
            :key="perm.user_id"
            class="flex items-center justify-between p-3 bg-slate-50 rounded-lg"
          >
            <div class="flex items-center gap-3 min-w-0">
              <div class="w-8 h-8 bg-blue-100 rounded-full flex items-center justify-center text-blue-600 font-medium text-sm shrink-0">
                {{ perm.user_id.charAt(0).toUpperCase() }}
              </div>
              <div class="min-w-0">
                <p class="text-sm font-medium text-slate-800 truncate">{{ perm.user_id }}</p>
                <p class="text-xs text-slate-500">{{ permissionLabel(perm.permission) }}</p>
              </div>
            </div>
            <IconButton
              :icon="UserMinus"
              class="danger"
              :label="`移除 ${perm.user_id} 权限`"
              @click="removePermission(perm.user_id)"
            />
          </div>
        </div>
      </div>
    </div>
  </BaseModal>
</template>
