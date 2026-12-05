import { computed, ref, type ComputedRef, type Ref } from 'vue'
import { storage } from '../services/nativeService.ts'
import { DEFAULT_STORAGE_TIMEOUT_MS, withTimeout } from '../utils/async.ts'

export const GPUI_ANNOUNCEMENT_STORAGE_KEY = 'orbit_gpui_release_banner_dismissed'

export interface UseGpuiAnnouncementBannerOptions {
  storageKey?: string
  timeoutMs?: number
}

export interface UseGpuiAnnouncementBannerReturn {
  isHydrated: Ref<boolean>
  isDismissed: Ref<boolean>
  isVisible: ComputedRef<boolean>
  loadState: () => Promise<void>
  dismiss: () => Promise<void>
}

export function useGpuiAnnouncementBanner(
  options: UseGpuiAnnouncementBannerOptions = {}
): UseGpuiAnnouncementBannerReturn {
  const storageKey = options.storageKey ?? GPUI_ANNOUNCEMENT_STORAGE_KEY
  const timeoutMs = options.timeoutMs ?? DEFAULT_STORAGE_TIMEOUT_MS

  const isHydrated = ref<boolean>(false)
  const isDismissed = ref<boolean>(false)
  const isVisible = computed(() => isHydrated.value && !isDismissed.value)

  const loadState = async (): Promise<void> => {
    try {
      const raw = await withTimeout(storage.getData(storageKey), timeoutMs)
      if (raw === 'true') {
        isDismissed.value = true
      }
    } catch (error) {
      // Fail open on storage timeout or read error so the announcement remains reachable.
      console.warn(`Failed to load GPUI release banner state for ${storageKey}:`, error)
    } finally {
      isHydrated.value = true
    }
  }

  const dismiss = async (): Promise<void> => {
    isDismissed.value = true
    try {
      await withTimeout(storage.setData(storageKey, 'true'), timeoutMs)
    } catch (error) {
      console.warn(`Failed to persist GPUI release banner dismissal for ${storageKey}:`, error)
    }
  }

  return {
    isHydrated,
    isDismissed,
    isVisible,
    loadState,
    dismiss
  }
}
