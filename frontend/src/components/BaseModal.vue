<script setup>
import { computed, ref, watch } from 'vue'
import { nextModalZIndex, vDialog } from '../dialog'

const props = defineProps({
  show: { type: Boolean, default: true },
  title: { type: String, default: '' },
  subtitle: { type: String, default: '' },
  ariaLabel: { type: String, default: '' },
  size: {
    type: String,
    default: 'md', // sm | md | lg | xl | full | drawer
  },
  closeDisabled: { type: Boolean, default: false },
  hideHeader: { type: Boolean, default: false },
  bodyClass: { type: String, default: '' },
})

const emit = defineEmits(['close'])
const zIndex = ref(nextModalZIndex())

watch(
  () => props.show,
  (visible) => {
    if (visible) zIndex.value = nextModalZIndex()
  },
)

const sizeClass = computed(() => {
  switch (props.size) {
    case 'sm':
      return 'base-modal-sm'
    case 'lg':
      return 'base-modal-lg'
    case 'xl':
      return 'base-modal-xl'
    case 'full':
      return 'base-modal-full'
    case 'drawer':
      return 'base-modal-drawer'
    default:
      return 'base-modal-md'
  }
})

const requestClose = () => {
  if (!props.closeDisabled) emit('close')
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="show"
      class="base-modal-overlay"
      :class="{ 'is-drawer': size === 'drawer' }"
      :style="{ zIndex }"
      @click.self="requestClose"
      @keydown.esc.stop="requestClose"
    >
      <section
        v-dialog
        class="base-modal-panel"
        :class="sizeClass"
        role="dialog"
        aria-modal="true"
        :aria-label="ariaLabel || title || '对话框'"
      >
        <header v-if="!hideHeader" class="panel-heading base-modal-header">
          <div class="min-w-0">
            <slot name="header">
              <h2>{{ title }}</h2>
              <p v-if="subtitle">{{ subtitle }}</p>
            </slot>
          </div>
          <div class="base-modal-header-actions">
            <slot name="header-actions" />
            <button
              type="button"
              class="plain-button"
              :disabled="closeDisabled"
              :aria-label="`关闭${title || '对话框'}`"
              @click="requestClose"
            >
              ✕
            </button>
          </div>
        </header>

        <div class="base-modal-body" :class="bodyClass">
          <slot />
        </div>

        <footer v-if="$slots.footer" class="base-modal-footer">
          <slot name="footer" />
        </footer>
      </section>
    </div>
  </Teleport>
</template>
