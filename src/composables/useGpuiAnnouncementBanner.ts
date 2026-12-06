import { computed, ref, type ComputedRef, type Ref } from 'vue'

export interface UseGpuiAnnouncementBannerReturn {
  isDismissed: Ref<boolean>
  isVisible: ComputedRef<boolean>
  dismiss: () => void
}

export function useGpuiAnnouncementBanner(): UseGpuiAnnouncementBannerReturn {
  const isDismissed = ref<boolean>(false)
  const isVisible = computed(() => !isDismissed.value)

  const dismiss = (): void => {
    isDismissed.value = true
  }

  return {
    isDismissed,
    isVisible,
    dismiss
  }
}
