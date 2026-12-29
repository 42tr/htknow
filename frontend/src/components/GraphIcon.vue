<script setup>
defineProps({ name: { type: String, required: true } })

const paths = {
  graph: 'M6 8a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm12 5a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM8 22a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM8.7 6.2l6.6 2.6M6.5 8l1 8M10.3 17.1l5.4-4.8',
  list: 'M8 5h13M8 12h13M8 19h13M3 5h.5M3 12h.5M3 19h.5',
  expand: 'M3 9V4a1 1 0 0 1 1-1h5m6 0h5a1 1 0 0 1 1 1v5M3 15v5a1 1 0 0 0 1 1h5m6 0h5a1 1 0 0 0 1-1v-5',
  shrink: 'M3 9h6V3m6 0v6h6M3 15h6v6m6 0v-6h6',
  close: 'M6 6l12 12M18 6 6 18',
  search: 'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 0 1 15 0ZM16 16l5 5',
  filter: 'M3 7h3m6 0h9M3 17h9m6 0h3M12 7a3 3 0 1 1-6 0 3 3 0 0 1 6 0Zm6 10a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  reset: 'M3 10a9 9 0 1 1 1.8 8M3 4v6h6',
  minus: 'M5 12h14',
  plus: 'M5 12h14M12 5v14',
  fit: 'M8 3H4a1 1 0 0 0-1 1v4m13-5h4a1 1 0 0 1 1 1v4M3 16v4a1 1 0 0 0 1 1h4m8 0h4a1 1 0 0 0 1-1v-4M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  help: 'M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 0 1 19 0ZM9.3 9.3a2.7 2.7 0 1 1 4.1 2.3c-1.2.7-1.4 1.2-1.4 2.2m0 3h.01',
  right: 'm9 6 6 6-6 6',
  outgoing: 'M4 12h16m-6-6 6 6-6 6',
  incoming: 'M20 12H4m6-6-6 6 6 6',
  layers: 'm12 3 10 5-10 5L2 8l10-5ZM2 12l10 5 10-5M2 16l10 5 10-5',
  file: 'M6 3h8l5 5v12a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Zm8 0v5h5m-11 5h8m-8 4h5',
}
</script>

<template>
  <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none"
    stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
    <g v-if="name === 'orbit'" stroke-width="1.6">
      <circle cx="12" cy="12" r="3" /><circle cx="6" cy="5" r="2" /><circle cx="19" cy="15" r="2" />
      <path d="M8 3a10 10 0 1 1-5 5M6 10a6 6 0 0 0 10 7M12 6a6 6 0 0 1 6 6" />
    </g>
    <path v-else :d="paths[name]" />
  </svg>
</template>
