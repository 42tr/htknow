<script setup>
import { useId } from 'vue'

defineProps({
  label: { type: String, required: true },
  options: { type: Array, required: true },
})
const selection = defineModel()
const name = useId()
</script>

<template>
  <fieldset class="text-sm text-slate-700">
    <legend class="font-medium mb-2">{{ label }}</legend>
    <div class="flex flex-wrap gap-2">
      <label
        v-for="option in options"
        :key="option.value"
        :title="option.description"
        class="inline-flex items-center gap-2 px-3 py-2.5 border rounded-xl cursor-pointer"
        :class="selection === option.value ? 'border-blue-500 bg-blue-50' : 'border-slate-200 hover:border-slate-300'"
      >
        <input v-model="selection" :name="name" type="radio" :value="option.value" />
        {{ option.label }}
      </label>
    </div>
  </fieldset>
</template>
