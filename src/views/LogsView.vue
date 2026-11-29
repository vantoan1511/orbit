<script setup lang="ts">
import LogHighlightRulesDialog from '@/components/logs/LogHighlightRulesDialog.vue'
import HighlightedText from '@/components/shared/HighlightedText.vue'
import { useLogHighlighting } from '@/composables/useLogHighlighting'
import { useLogSelection } from '@/composables/useLogSelection'
import { useLogStream } from '@/composables/useLogStream'
import { ArrowLeft } from '@lucide/vue'
import Button from 'primevue/button'
import Checkbox from 'primevue/checkbox'
import InputText from 'primevue/inputtext'
import Menu from 'primevue/menu'
import type { MenuItem } from 'primevue/menuitem'
import Select from 'primevue/select'
import ToggleSwitch from 'primevue/toggleswitch'
import { useToast } from 'primevue/usetoast'
import VirtualScroller from 'primevue/virtualscroller'
import { useRouter } from 'vue-router'

import { useKubernetesStore } from '@/stores/kubernetesStore'
import { useLogsStore } from '@/stores/logsStore'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  formatWorkloadContextBadge,
  recalculateVirtualScroller,
  handleDownloadLogsNotification,
  CONSOLE_CONTAINER_CLASSES,
  LOG_ROW_CLASSES,
  LOG_ORIGIN_BADGE_CLASSES
} from '@/utils/logsViewHelpers'

const router = useRouter()
const toast = useToast()
const k8sStore = useKubernetesStore()
const logsStore = useLogsStore()

const consoleContainerRef = ref<HTMLElement | null>(null)
let resizeObserver: ResizeObserver | null = null

const {
  selectedNamespace,
  selectedWorkloadName,
  selectedWorkloadKind,
  selectedPodName,
  selectedContainerName,
  tailLines,
  tailLinesOptions,
  podOptions,
  containerOptions
} = useLogSelection()

const workloadBadge = computed(() =>
  formatWorkloadContextBadge(
    selectedWorkloadKind.value,
    selectedWorkloadName.value,
    selectedNamespace.value
  )
)

watch(
  [
    selectedNamespace,
    selectedWorkloadKind,
    selectedWorkloadName,
    selectedPodName,
    selectedContainerName
  ],
  ([ns, kind, workload, pod, container]) => {
    if (ns && workload) {
      logsStore.addRecentLog({
        namespace: ns,
        workloadKind: kind,
        workloadName: workload,
        pod: pod || 'All',
        container: container || 'All',
        clusterId: k8sStore.activeClusterId ?? undefined
      })
    }
  },
  { immediate: true }
)

const logHighlighting = useLogHighlighting()
const { showRulesDialog, loadRules, getLogLevelColor } = logHighlighting

const {
  searchQuery,
  isRegex,
  isExclude,
  showTimestamps,
  isPaused,
  isFullscreen,
  isFollowing,
  filteredLogLines,
  virtualScrollerRef,
  isAtBottom,
  onScroll,
  scrollToBottom,
  clearLogs,
  downloadLogs,
  copyLogs,
  isCopied,
  isRefreshing,
  refreshLogs
} = useLogStream({
  selectedNamespace,
  selectedWorkloadName,
  selectedWorkloadKind,
  selectedPodName,
  selectedContainerName,
  tailLines,
  onMountedCallback: loadRules
})

const handleRecalculate = () => {
  recalculateVirtualScroller(
    virtualScrollerRef.value as { init?: () => void } | null,
    isFollowing.value,
    scrollToBottom
  )
}

const handleDownloadLogs = async () => {
  const result = await downloadLogs()
  handleDownloadLogsNotification(result, toast)
}

const copyDownloadMenuRef = ref<InstanceType<typeof Menu> | null>(null)
const moreMenuRef = ref<InstanceType<typeof Menu> | null>(null)

const copyDownloadMenuItems = computed<MenuItem[]>(() => [
  {
    label: isCopied.value ? 'Copied' : 'Copy Logs',
    icon: isCopied.value ? 'pi pi-check' : 'pi pi-copy',
    command: () => void copyLogs()
  },
  {
    label: 'Download Logs',
    icon: 'pi pi-download',
    command: () => void handleDownloadLogs()
  }
])

const moreMenuItems = computed<MenuItem[]>(() => [
  {
    label: 'Clear Logs',
    icon: 'pi pi-trash',
    command: () => clearLogs()
  },
  {
    label: 'Highlight Rules',
    icon: 'pi pi-palette',
    command: () => {
      showRulesDialog.value = true
    }
  },
  {
    label: isFullscreen.value ? 'Exit Fullscreen' : 'Fullscreen',
    icon: isFullscreen.value ? 'pi pi-window-minimize' : 'pi pi-window-maximize',
    command: () => {
      isFullscreen.value = !isFullscreen.value
    }
  }
])

watch(isFullscreen, async () => {
  await nextTick()
  handleRecalculate()
})

onMounted(() => {
  if (typeof ResizeObserver !== 'undefined' && consoleContainerRef.value) {
    resizeObserver = new ResizeObserver(() => {
      handleRecalculate()
    })
    resizeObserver.observe(consoleContainerRef.value)
  }
})

onUnmounted(() => {
  if (resizeObserver) {
    resizeObserver.disconnect()
    resizeObserver = null
  }
})

// Fixed row height for VirtualScroller; must stay in sync with item padding/font.
const LOG_ITEM_HEIGHT = 28
</script>

<template>
  <div
    data-component="logs-view"
    class="flex flex-col gap-2.5 h-full min-h-0 flex-1 overflow-hidden"
    :class="{ 'fixed inset-0 z-50 bg-(--bg-app) p-4 h-screen': isFullscreen }"
  >
    <!-- Header -->
    <div class="flex items-center justify-between shrink-0" v-if="!isFullscreen">
      <div class="flex items-center gap-2">
        <Button
          severity="secondary"
          variant="text"
          size="small"
          v-tooltip.bottom="'Back'"
          @click="router.back()"
        >
          <ArrowLeft class="w-4 h-4" />
        </Button>
        <div class="flex items-baseline gap-2">
          <h2 class="text-lg font-bold tracking-tight text-primary leading-none">Logs</h2>
          <span class="text-xs text-muted-color">Stream logs from container in real-time</span>
        </div>
      </div>
    </div>

    <!-- Controls Bar -->
    <div
      class="bg-(--bg-card) border border-(--border) rounded-[var(--ui-radius-card)] p-3 flex flex-col gap-2.5 shrink-0"
    >
      <!-- Row 1: Context Selection & Actions -->
      <div class="flex items-center justify-between gap-4 flex-wrap">
        <div class="flex items-center gap-3 flex-wrap">
          <!-- Workload Context Badge -->
          <div
            v-if="workloadBadge.badgeText"
            class="inline-flex items-center gap-1.5 px-2 py-1 rounded bg-(--bg-hover) text-xs font-mono text-primary border border-(--border) select-none shrink-0"
            v-tooltip.bottom="
              workloadBadge.subText ? `Namespace: ${workloadBadge.subText}` : undefined
            "
          >
            <span class="font-semibold">{{ workloadBadge.badgeText }}</span>
            <span v-if="workloadBadge.subText" class="text-muted-color text-[11px]">
              ({{ workloadBadge.subText }})
            </span>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            <span
              class="text-[10px] font-semibold tracking-wider text-muted-color uppercase select-none"
              >Pod</span
            >
            <Select
              v-model="selectedPodName"
              :options="podOptions"
              variant="filled"
              size="small"
              class="text-xs min-w-32 max-w-56"
            />
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <span
              class="text-[10px] font-semibold tracking-wider text-muted-color uppercase select-none"
              >Container</span
            >
            <Select
              v-model="selectedContainerName"
              :options="containerOptions"
              variant="filled"
              size="small"
              class="text-xs min-w-32 max-w-56"
            />
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <span
              class="text-[10px] font-semibold tracking-wider text-muted-color uppercase select-none"
              >Lines</span
            >
            <Select
              v-model="tailLines"
              :options="tailLinesOptions"
              optionLabel="label"
              optionValue="value"
              variant="filled"
              size="small"
              class="text-xs min-w-28"
            />
          </div>
        </div>

        <div class="flex items-center gap-1">
          <Button
            severity="secondary"
            variant="text"
            size="small"
            class="p-1 w-7 h-7"
            icon="pi pi-refresh"
            :loading="isRefreshing"
            v-tooltip.bottom="'Refresh Stream'"
            @click="refreshLogs"
          />
          <Button
            severity="secondary"
            variant="text"
            size="small"
            class="p-1 w-7 h-7"
            :icon="isPaused ? 'pi pi-play' : 'pi pi-pause'"
            v-tooltip.bottom="isPaused ? 'Resume Stream' : 'Pause Stream'"
            @click="isPaused = !isPaused"
          />
          <Button
            severity="secondary"
            variant="text"
            size="small"
            class="p-1 w-7 h-7"
            :icon="isCopied ? 'pi pi-check' : 'pi pi-copy'"
            :disabled="filteredLogLines.length === 0"
            aria-haspopup="true"
            aria-controls="logs-copy-download-menu"
            v-tooltip.bottom="'Copy & Download'"
            @click="copyDownloadMenuRef?.toggle($event)"
          />
          <Menu
            id="logs-copy-download-menu"
            ref="copyDownloadMenuRef"
            :model="copyDownloadMenuItems"
            popup
          />
          <Button
            severity="secondary"
            variant="text"
            size="small"
            class="p-1 w-7 h-7"
            icon="pi pi-ellipsis-v"
            aria-haspopup="true"
            aria-controls="logs-more-menu"
            v-tooltip.bottom="'More'"
            @click="moreMenuRef?.toggle($event)"
          />
          <Menu id="logs-more-menu" ref="moreMenuRef" :model="moreMenuItems" popup />
        </div>
      </div>

      <!-- Row 2: Search & Display Toggles -->
      <div class="flex items-center justify-between gap-4 flex-wrap">
        <div class="flex items-center gap-3 flex-1 min-w-64 max-w-xl">
          <IconField class="flex-1">
            <InputIcon class="pi pi-search" />
            <InputText
              v-model="searchQuery"
              placeholder="Search logs..."
              variant="filled"
              size="small"
              fluid
              class="text-xs"
            />
            <InputIcon
              v-if="searchQuery"
              class="pi pi-times cursor-pointer hover:text-primary transition-colors"
              @click="searchQuery = ''"
            />
          </IconField>
          <div class="flex items-center gap-1.5 shrink-0">
            <Checkbox v-model="isRegex" inputId="is-regex" binary />
            <label for="is-regex" class="text-xs text-muted-color cursor-pointer select-none"
              >Regex</label
            >
          </div>
          <div class="flex items-center gap-1.5 shrink-0">
            <Checkbox v-model="isExclude" inputId="is-exclude" binary />
            <label for="is-exclude" class="text-xs text-muted-color cursor-pointer select-none"
              >Exclude</label
            >
          </div>
        </div>

        <div class="flex items-center gap-4 shrink-0">
          <div class="flex items-center gap-1.5 shrink-0">
            <Checkbox v-model="showTimestamps" inputId="show-timestamps" binary />
            <label for="show-timestamps" class="text-xs text-muted-color cursor-pointer select-none"
              >Timestamps</label
            >
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <ToggleSwitch v-model="isFollowing" inputId="is-following" />
            <label for="is-following" class="text-xs text-muted-color cursor-pointer select-none"
              >Follow</label
            >
          </div>
        </div>
      </div>
    </div>

    <!-- Console Viewer -->
    <div ref="consoleContainerRef" :class="CONSOLE_CONTAINER_CLASSES">
      <div
        v-if="filteredLogLines.length === 0"
        class="flex flex-col items-center justify-center h-full text-muted-color text-xs"
      >
        <p>No log lines streamed or matching query.</p>
      </div>
      <VirtualScroller
        v-else
        ref="virtualScrollerRef"
        :items="filteredLogLines"
        :itemSize="LOG_ITEM_HEIGHT"
        scrollHeight="100%"
        class="h-full w-full"
        @scroll="onScroll"
      >
        <template #item="{ item: line, options }">
          <div :style="{ height: options.itemSize + 'px' }" :class="LOG_ROW_CLASSES">
            <!-- Timestamps -->
            <span
              v-if="showTimestamps && line.timestamp"
              class="text-zinc-500 font-mono text-[11px] select-none shrink-0"
            >
              {{ line.timestamp }}
            </span>

            <!-- Origin Pod/Container Badge -->
            <span :class="LOG_ORIGIN_BADGE_CLASSES">
              [{{ line.pod.split('-').pop() }}/{{ line.container }}]
            </span>

            <!-- Log Content -->
            <span class="flex-1" :class="getLogLevelColor(line.text)">
              <HighlightedText
                :text="line.text"
                :query="isExclude ? '' : searchQuery"
                :is-regex="isRegex"
              />
            </span>
          </div>
        </template>
      </VirtualScroller>

      <!-- Scroll to Bottom Button -->
      <Transition
        enter-active-class="transition duration-200 ease-out"
        enter-from-class="opacity-0 translate-y-2"
        enter-to-class="opacity-100 translate-y-0"
        leave-active-class="transition duration-150 ease-in"
        leave-from-class="opacity-100 translate-y-0"
        leave-to-class="opacity-0 translate-y-2"
      >
        <Button
          v-if="!isAtBottom && filteredLogLines.length > 0"
          icon="pi pi-arrow-down"
          rounded
          class="absolute bottom-6 left-1/2 -translate-x-1/2 shadow-lg z-10"
          size="small"
          severity="secondary"
          v-tooltip.top="'Scroll to bottom'"
          @click="scrollToBottom"
        />
      </Transition>
    </div>

    <!-- Highlight Rules Config Dialog -->
    <LogHighlightRulesDialog v-model:visible="showRulesDialog" :highlighting="logHighlighting" />
  </div>
</template>
