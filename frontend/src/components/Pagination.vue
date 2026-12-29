<script setup>
import { ChevronLeft, ChevronRight } from '@lucide/vue'
import IconButton from './IconButton.vue'
import { computed } from 'vue'

const props = defineProps({
  page: {
    type: Number,
    required: true,
  },
  size: {
    type: Number,
    required: true,
  },
  total: {
    type: Number,
    required: true,
  },
  sizes: {
    type: Array,
    default: () => [10, 20, 50],
  },
})

const emit = defineEmits(['update:page', 'update:size', 'change'])

const totalPages = computed(() => Math.max(1, Math.ceil(props.total / props.size)))

const visiblePages = computed(() => {
  const current = props.page
  const last = totalPages.value
  if (last <= 7) {
    return Array.from({ length: last }, (_, i) => i + 1)
  }
  if (current <= 4) {
    return [1, 2, 3, 4, 5, '...', last]
  }
  if (current >= last - 3) {
    return [1, '...', last - 4, last - 3, last - 2, last - 1, last]
  }
  return [1, '...', current - 1, current, current + 1, '...', last]
})

function setPage(p) {
  if (p === '...' || p < 1 || p > totalPages.value || p === props.page) return
  emit('update:page', p)
  emit('change')
}

function prev() {
  if (props.page > 1) setPage(props.page - 1)
}

function next() {
  if (props.page < totalPages.value) setPage(props.page + 1)
}

function onSizeChange(event) {
  emit('update:size', Number(event.target.value))
  emit('update:page', 1)
  emit('change')
}
</script>

<template>
  <nav v-if="total > Math.min(...sizes, size)" aria-label="分页" class="pagination">
    <select :value="size" aria-label="每页条数" @change="onSizeChange">
      <option v-for="s in sizes" :key="s" :value="s">{{ s }} / 页</option>
    </select>
    <div class="flex items-center gap-1">
      <IconButton :icon="ChevronLeft" label="上一页" :disabled="page <= 1" @click="prev" />
      <button
        v-for="(p, i) in visiblePages"
        :key="i"
        type="button"
        class="page-number icon-button"
        :aria-current="p === page ? 'page' : undefined"
        :disabled="p === '...'"
        @click="setPage(p)"
      >
        {{ p }}
      </button>
      <span class="page-summary">{{ page }} / {{ totalPages }}</span>
      <IconButton :icon="ChevronRight" label="下一页" :disabled="page >= totalPages" @click="next" />
    </div>
  </nav>
</template>

<style scoped>
.pagination {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  font-size: 13px;
  color: var(--color-text-secondary);
}
.pagination select { padding: 6px; background: var(--color-surface); border: 1px solid var(--color-border); border-radius: 8px; }
.page-summary { display: none; }
@media (max-width: 620px) {
  .page-number { display: none; }
  .page-summary { display: inline; }
}
</style>
