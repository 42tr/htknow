<script setup>
import { Loading } from '@element-plus/icons-vue'

defineProps({
  icon: { type: [Object, Function], required: true },
  label: { type: String, required: true },
  primary: Boolean,
  danger: Boolean,
  busy: Boolean,
})
</script>

<template>
  <button
    type="button"
    :title="label"
    :aria-label="label"
    :aria-busy="busy || undefined"
    class="inline-flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-lg border transition disabled:cursor-not-allowed disabled:opacity-55"
    :class="[
      primary
        ? 'border-cm-focus bg-cm-accent text-cm-on-accent shadow-cm-glow-soft hover:bg-cm-brand-secondary'
        : 'border-transparent bg-transparent hover:bg-cm-accent-soft',
      !primary && (danger ? 'text-cm-danger' : 'text-cm-secondary hover:text-cm-accent'),
    ]"
  >
    <el-icon :size="18" aria-hidden="true">
      <Loading v-if="busy" class="animate-spin" />
      <component v-else :is="icon" />
    </el-icon>
  </button>
</template>
