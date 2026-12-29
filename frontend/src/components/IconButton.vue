<script setup>
import { LoaderCircle } from '@lucide/vue'

defineProps({
  icon: { type: [Object, Function], required: true },
  label: { type: String, required: true },
  busy: Boolean,
})
</script>

<template>
  <button
    type="button"
    class="icon-button"
    :aria-label="label"
    :title="label"
    :aria-busy="busy || undefined"
  >
    <LoaderCircle v-if="busy" class="animate-spin" aria-hidden="true" />
    <component v-else :is="icon" aria-hidden="true" />
  </button>
</template>
