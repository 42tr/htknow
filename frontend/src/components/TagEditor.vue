<script setup>
import { ref } from 'vue'
import { Plus, X } from '@lucide/vue'
import { toast } from '../feedback'
import IconButton from './IconButton.vue'

const tags = defineModel({ type: Array, required: true })
const draft = ref('')

function addTag() {
  const tag = draft.value.trim()
  if (!tag) return
  if (tags.value.includes(tag)) {
    toast.info('该标签已存在')
    return
  }
  tags.value = [...tags.value, tag]
  draft.value = ''
}
</script>

<template>
  <div>
    <div class="flex gap-2">
      <input
        v-model="draft"
        type="text"
        aria-label="标签名称"
        placeholder="标签"
        class="min-w-0 flex-1 px-3 py-2 border border-slate-200 rounded-lg text-sm"
        @keydown.enter="!$event.isComposing && addTag()"
      />
      <IconButton :icon="Plus" label="添加标签" class="secondary-button" :disabled="!draft.trim()" @click="addTag" />
    </div>
    <div v-if="tags.length" class="flex flex-wrap gap-2 mt-3">
      <span v-for="(tag, i) in tags" :key="i" class="inline-flex items-center pl-3 bg-blue-50 text-blue-700 rounded-lg text-sm min-w-0">
        <span class="truncate" :title="tag">{{ tag }}</span>
        <IconButton :icon="X" class="compact danger" :label="`移除标签 ${tag}`" @click="tags = tags.filter((_, index) => i !== index)" />
      </span>
    </div>
  </div>
</template>
