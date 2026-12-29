<script setup>
import { CircleCheck, CircleDashed, CircleHelp, CircleMinus, CircleX, Clock3 } from '@lucide/vue'
import IconLabel from './IconLabel.vue'

defineProps({ state: { type: String, required: true } })
const statuses = {
  completed: { icon: CircleCheck, label: '已完成', color: 'text-emerald-600' },
  processing: { icon: CircleDashed, label: '处理中', color: 'text-blue-600' },
  pending: { icon: Clock3, label: '待处理', color: 'text-amber-600' },
  failed: { icon: CircleX, label: '处理失败', color: 'text-red-600' },
  skipped: { icon: CircleMinus, label: '不解析', color: 'text-slate-500' },
  unknown: { icon: CircleHelp, label: '未知状态', color: 'text-slate-500' },
}
</script>

<template>
  <IconLabel :icon="statuses[state].icon" :label="statuses[state].label" :class="statuses[state].color">
    <slot />
  </IconLabel>
</template>
