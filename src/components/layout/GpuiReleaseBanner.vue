<script setup lang="ts">
import { useGpuiAnnouncementBanner } from '@/composables/useGpuiAnnouncementBanner'
import { Sparkles, X } from '@lucide/vue'
import Button from 'primevue/button'
import { onMounted } from 'vue'

const { isVisible, loadState, dismiss } = useGpuiAnnouncementBanner()

onMounted(() => {
  void loadState()
})
</script>

<template>
  <div
    v-if="isVisible"
    data-component="gpui-release-banner"
    role="status"
    aria-live="polite"
    class="flex items-center justify-between gap-3 px-3 py-1.5 shrink-0 border-b border-(--border) bg-(--info-soft) text-xs text-primary"
  >
    <div class="flex items-center gap-2 min-w-0">
      <Sparkles :size="14" class="shrink-0 text-(--info)" aria-hidden="true" />
      <p class="truncate">
        <span class="font-semibold">Native Rust UI coming next release</span>
        <span class="text-muted-color">
          — Orbit is moving to a faster, lighter GPUI desktop experience.
        </span>
      </p>
    </div>

    <Button
      v-tooltip.left="'Dismiss announcement'"
      variant="text"
      severity="secondary"
      size="small"
      aria-label="Dismiss announcement"
      class="shrink-0 text-muted-color hover:text-primary"
      @click="dismiss"
    >
      <template #icon>
        <X :size="12" />
      </template>
    </Button>
  </div>
</template>
