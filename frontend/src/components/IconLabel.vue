<script setup>
defineProps({
  icon: { type: [Object, Function], required: true },
  label: { type: String, required: true },
})
</script>

<template>
  <span class="icon-label" :title="label">
    <component :is="icon" :size="16" :stroke-width="1.8" aria-hidden="true" />
    <span class="sr-only">{{ label }}</span>
    <slot />
  </span>
</template>

<style scoped>
.icon-label { display: inline-flex; align-items: center; gap: 5px; flex-shrink: 0; }
</style>
