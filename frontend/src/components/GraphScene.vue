<script setup>
import { computed, useId } from 'vue'

// The homepage and the explorer have different layouts and controls but use
// exactly the same artwork. All coordinates are in the caller's viewBox.
const props = defineProps({
  points: { type: Array, required: true },
  paths: { type: Array, required: true },
  pulse: Object,
  width: { type: Number, required: true },
  height: { type: Number, required: true },
})
const uid = useId()
const colors = computed(() => [...new Set(props.points.map(p => p.color))])
const dense = computed(() => props.points.length > 42)
const compact = computed(() => Math.min(props.width, props.height) < 480)
const signals = computed(() => props.paths.filter(path => !path.dim).slice(0, 6))

// The tiny decorative sparks have no IDs, focus targets or relationship data.
// Generate the offsets once so that they follow their node during a drag.
const stars = Array.from({ length: 360 }, () => ({
  x: Math.random() * 700, y: Math.random() * 700, r: Math.random() * 1.4,
}))
const sparks = Array.from({ length: 24 }, () => Array.from({ length: 5 }, () => {
  const angle = Math.random() * 2 * Math.PI
  const distance = 46 + Math.random() * 68
  return { x: Math.cos(angle) * distance, y: Math.sin(angle) * distance, r: 1 + Math.random() * 3 }
}))
const sparkCount = computed(() => {
  if (dense.value) return 0
  const space = props.width * props.height / Math.max(1, props.points.length)
  return Math.min(5, Math.floor(space / 6500))
})
</script>

<template>
  <svg class="graph-scene" :viewBox="'0 0 ' + width + ' ' + height" :class="{ dense }">
    <defs>
      <pattern v-once :id="uid + '-stars'" patternUnits="userSpaceOnUse" width="700" height="700">
        <g opacity=".38" fill="#95e9dd">
          <circle v-for="(s, i) in stars" :key="i" :cx="s.x" :cy="s.y" :r="s.r" />
        </g>
      </pattern>
      <radialGradient v-for="color in colors" :id="uid + '-halo-' + color.slice(1)" :key="color">
        <stop :stop-color="color" stop-opacity=".32" />
        <stop offset="1" :stop-color="color" stop-opacity="0" />
      </radialGradient>
      <marker v-for="kind in ['arrow', 'active']" :id="uid + '-' + kind" :key="kind"
        orient="auto" refX="7" refY="3" markerUnits="userSpaceOnUse" markerWidth="7" markerHeight="6">
        <path d="M0 0L7 3L0 6Z" :fill="kind === 'active' ? 'var(--color-primary)' : 'currentColor'" />
      </marker>
    </defs>
    <g aria-hidden="true" pointer-events="none">
      <rect :width="width" :height="height" :fill="'url(#' + uid + '-stars)'" />
      <g v-if="sparkCount" class="sparks">
        <g v-for="(point, i) in points.slice(0, sparks.length)" :key="point.id"
          :transform="'translate(' + point.x + ' ' + point.y + ') scale(' + (compact ? .62 : 1) + ')'"
          :opacity="point.dim ? .2 : 1">
          <g v-for="(s, j) in sparks[i].slice(0, sparkCount)" :key="j">
            <line :x2="s.x" :y2="s.y" stroke="#8ad3db" opacity=".1" />
            <circle :cx="s.x" :cy="s.y" :r="s.r * .78" :fill="point.color" opacity=".55" />
          </g>
        </g>
      </g>
      <template v-for="(point, i) in points" :key="'halo-' + point.id">
        <circle v-if="!point.dim && (!dense || i < 4 || point.hot)" class="halo"
          :cx="point.x" :cy="point.y" :style="{ '--index': i }" :r="point.r * 2 + (compact ? 20 : 32)"
          :fill="'url(#' + uid + '-halo-' + point.color.slice(1) + ')'" />
      </template>
      <path v-for="path in paths" :key="path.id" class="connection"
        :class="{ lit: path.lit, dim: path.dim }" :d="path.d"
        :marker-end="path.arrow ? 'url(#' + uid + (path.lit ? '-active)' : '-arrow)') : null" />
      <path v-for="(path, i) in signals" :key="'signal-' + path.id" class="signal" pathLength="100"
        :stroke="path.color" :style="{ animationDelay: (-i * 1.37) + 's' }" :d="path.d" />
      <g v-for="point in points" :key="'point-' + point.id" class="orb"
        :class="{ highlighted: point.hot, dim: point.dim }" :color="point.color"
        :transform="'translate(' + point.x + ' ' + point.y + ')'">
        <circle :r="point.r + (dense && !point.hot ? 2 : compact ? 5 : 7)" fill="none"
          stroke="currentColor" opacity=".45" :stroke-dasharray="point.related ? '3 3' : null" />
        <circle v-if="pulse?.id === point.id" :key="pulse.key" class="ripple"
          :r="point.r + 8" fill="none" stroke="currentColor" />
        <circle class="core" :r="point.r" fill="currentColor" />
      </g>
    </g>
    <slot />
  </svg>
</template>

<style scoped>
.graph-scene { color: var(--color-text-secondary); }
.connection, .signal { fill: none; }
.connection { stroke: currentColor; stroke-width: 1.25; opacity: .55; }
.dense .connection:not(.lit, .dim) { stroke-width: 1; opacity: .42; }
.connection.lit { stroke: var(--color-primary); stroke-width: 2; opacity: .9; }
.connection.dim { opacity: .085; }
.signal, .ripple { opacity: 0; }
.highlighted .core { filter: drop-shadow(0 0 8px currentColor); }
.orb.dim { opacity: .28; }

@media (prefers-reduced-motion: no-preference) {
  .connection { transition: stroke .2s, stroke-width .2s, opacity .2s; }
  .orb { transition: opacity .2s; }
  .signal {
    stroke-linecap: round;
    stroke-width: 2.5;
    stroke-dasharray: 4 106;
    animation: travel 5.8s linear infinite;
  }
  .core, .halo, .ripple {
    transform-box: fill-box;
    transform-origin: center;
  }
  .core { transition: transform .22s ease-out; }
  .highlighted .core { transform: scale(1.12); }
  .halo { animation: breathe 5s ease-in-out calc(var(--index) * -.71s) infinite; }
  .ripple { animation: radiate .68s ease-out; }
}
@keyframes breathe {
  0%, 100% { transform: scale(.85); opacity: .55; }
  50% { transform: scale(1.12); opacity: 1; }
}
@keyframes travel {
  0% { stroke-dashoffset: 4; }
  10%, 39% { opacity: .9; }
  50%, 100% { stroke-dashoffset: -100; opacity: 0; }
}
@keyframes radiate {
  from { opacity: .95; stroke-width: 2; }
  to { transform: scale(2.1); opacity: 0; }
}
</style>
