<template>
  <svg class="library-wave" aria-hidden="true" viewBox="0 0 600 200" preserveAspectRatio="none">
    <defs>
      <linearGradient id="library-strand">
        <stop stop-color="#64e8d3" stop-opacity="0"/>
        <stop offset=".36" stop-color="#64e8d3"/>
        <stop offset=".76" stop-color="#75baff"/>
        <stop offset="1" stop-color="#b79bff"/>
      </linearGradient>
    </defs>
    <g fill="none" stroke="url(#library-strand)">
      <path v-for="i in 28" :key="i" stroke-width=".7" opacity=".45"
        :d="`M0 160 C180 ${188-i*6} 218 ${-102+i*10} 366 ${81+i*2} S540 ${221-i*8} 640 ${-41+i*5}`"/>
      <path class="pulse" pathLength="100" stroke-width="2" stroke-linecap="round"
        d="M0 160 C180 140 218 -22 366 97 S540 157 640 -1"/>
    </g>
    <g v-for="([x,y,r], i) in [[146,96,3],[258,52,5],[366,97,4],[468,155,6],[550,121,3]]"
      :key="i" :transform="`translate(${x} ${y})`" :fill="i > 2 ? '#91afff' : '#71f5d9'">
      <circle class="aura" :r="r * 3" opacity=".16" :style="{animationDelay: -i + 's'}"/>
      <circle :r="r"/>
    </g>
  </svg>
</template>

<style scoped>
.library-wave {
  position: absolute;
  inset: 0 0 0 auto;
  width: 54%;
  height: 100%;
  pointer-events: none;
  mask-image: linear-gradient(90deg, transparent, black 36%);
}
@media (max-width: 1050px) {
  .library-wave { opacity: .52; width: 48%; }
}
@media (max-width: 600px) {
  .library-wave { height: 110px; width: 56%; opacity: .38; }
}
.pulse { stroke-dasharray: 5 100; }
@media (prefers-reduced-motion: no-preference) {
  .pulse { animation: flow 6s linear infinite; }
  .aura { animation: glow 4s ease-in-out infinite; }
}
@keyframes flow { to { stroke-dashoffset: -105; } }
@keyframes glow { 50% { opacity: .35; transform: scale(1.28); } }
</style>
