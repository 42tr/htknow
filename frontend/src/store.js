import { ref } from 'vue'
import { api } from './api'

export const currentKb = ref({ id: null, name: '所有知识库' })

export const setCurrentKb = (kb) => {
  currentKb.value = kb
}

export const sliceTypes = ref([])
export const sliceTypesLoading = ref(false)
export const sliceTypesError = ref('')

let sliceTypesPromise = null

export async function ensureSliceTypes(force = false) {
  if (!force && sliceTypes.value.length > 0) return sliceTypes.value
  if (sliceTypesPromise && !force) return sliceTypesPromise
  sliceTypesLoading.value = true
  sliceTypesError.value = ''
  sliceTypesPromise = api
    .getSliceTypes()
    .then((data) => {
      sliceTypes.value = Array.isArray(data) ? data : []
      return sliceTypes.value
    })
    .catch((err) => {
      sliceTypesError.value = err?.message || '获取切片方式失败'
      throw err
    })
    .finally(() => {
      sliceTypesLoading.value = false
      sliceTypesPromise = null
    })
  return sliceTypesPromise
}
