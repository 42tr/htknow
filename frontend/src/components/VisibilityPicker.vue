<script setup>
import ChoiceGroup from './ChoiceGroup.vue'

const isPublic = defineModel({ type: Boolean, required: true })
const options = [
  { value: false, label: '私有' },
  { value: true, label: '公开' },
]
</script>

<template>
  <ChoiceGroup v-model="isPublic" label="可见性" :options="options" />
</template>
