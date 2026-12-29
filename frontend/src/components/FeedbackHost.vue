<script setup>
import { vDialog } from '../dialog'
import { activeConfirm, dismissToast, resolveConfirm, toasts } from '../feedback'
</script>

<template>
  <Teleport to="body">
    <div
      v-if="toasts.length"
      class="toast-stack"
      role="region"
      aria-label="系统通知"
      aria-live="polite"
    >
      <div
        v-for="item in toasts"
        :key="item.id"
        class="toast-item"
        :class="`toast-${item.type}`"
        :role="item.type === 'error' ? 'alert' : 'status'"
      >
        <span class="toast-message">{{ item.message }}</span>
        <button
          type="button"
          class="toast-close"
          aria-label="关闭通知"
          @click="dismissToast(item.id)"
        >
          ✕
        </button>
      </div>
    </div>

    <div
      v-if="activeConfirm"
      class="confirm-overlay"
      @click.self="resolveConfirm(false)"
      @keydown.esc.stop="resolveConfirm(false)"
    >
      <section
        v-dialog
        class="confirm-dialog"
        role="alertdialog"
        aria-modal="true"
        :aria-label="activeConfirm.title"
      >
        <h2>{{ activeConfirm.title }}</h2>
        <p>{{ activeConfirm.message }}</p>
        <div class="dialog-actions">
          <button
            type="button"
            class="secondary-button"
            @click="resolveConfirm(false)"
          >
            {{ activeConfirm.cancelText }}
          </button>
          <button
            type="button"
            class="primary-button"
            :class="{ 'danger-button': activeConfirm.danger }"
            @click="resolveConfirm(true)"
          >
            {{ activeConfirm.confirmText }}
          </button>
        </div>
      </section>
    </div>
  </Teleport>
</template>
