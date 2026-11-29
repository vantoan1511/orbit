import {
  ref,
  shallowRef,
  computed,
  watch,
  onMounted,
  onUnmounted,
  nextTick,
  getCurrentInstance,
  type Ref
} from 'vue'
import { kubernetesService } from '../services/kubernetesService.ts'
import { events, filesystem, os } from '../services/nativeService.ts'
import { OrbitEvents, TAIL_ALL_LINES } from '../types/events.ts'
import type { VirtualScrollerMethods } from 'primevue/virtualscroller'

export interface LogLine {
  pod: string
  container: string
  text: string
  timestamp?: string
}

export interface FilterLogLinesOptions {
  query: string
  isRegex: boolean
  isExclude: boolean
  tailLines: number
}

export function filterAndPaginateLogLines(
  lines: LogLine[],
  options: FilterLogLinesOptions
): LogLine[] {
  const paginate = (items: LogLine[]) =>
    options.tailLines > 0 && items.length > options.tailLines
      ? items.slice(-options.tailLines)
      : items

  if (!options.query || options.query.trim().length === 0) {
    return paginate(lines)
  }

  let regex: RegExp | null = null
  if (options.isRegex) {
    try {
      regex = new RegExp(options.query, 'i')
    } catch {
      return paginate(lines)
    }
  }

  const lower = options.query.toLowerCase()
  const filtered = lines.filter((line) => {
    const matched = regex ? regex.test(line.text) : line.text.toLowerCase().includes(lower)
    return options.isExclude ? !matched : matched
  })

  return paginate(filtered)
}

export interface DownloadLogsResult {
  status: 'saved' | 'cancelled' | 'error'
  filePath?: string
  error?: string
}

export function useLogStream(options: {
  selectedNamespace: Ref<string>
  selectedWorkloadName: Ref<string>
  selectedWorkloadKind: Ref<string>
  selectedPodName: Ref<string>
  selectedContainerName: Ref<string>
  tailLines: Ref<number>
  onMountedCallback?: () => Promise<void>
}) {
  const logLines = shallowRef<LogLine[]>([])
  let internalBuffer: LogLine[] = []
  const maxLogLines = 2000
  // Maximum lines retained in All mode to prevent unbounded memory growth.
  const maxLogLinesAll = 100_000
  const virtualScrollerRef = ref<VirtualScrollerMethods | null>(null)

  const searchQuery = ref<string>('')
  const isRegex = ref<boolean>(false)
  const isExclude = ref<boolean>(false)
  const showTimestamps = ref<boolean>(true)
  const isPaused = ref<boolean>(false)
  const isFullscreen = ref<boolean>(false)
  const isFollowing = ref<boolean>(true)
  const isRefreshing = ref<boolean>(false)
  let refreshTimeout: ReturnType<typeof setTimeout> | null = null
  let filterDebounceTimer: ReturnType<typeof setTimeout> | null = null

  const startStreaming = async () => {
    internalBuffer = []
    logLines.value = []
    await kubernetesService.stopLogs()

    if (!options.selectedNamespace.value || !options.selectedWorkloadName.value) return

    const hasFilter = searchQuery.value.trim().length > 0
    await kubernetesService.streamLogs({
      namespace: options.selectedNamespace.value,
      workload: options.selectedWorkloadName.value,
      kind: options.selectedWorkloadKind.value,
      pod: options.selectedPodName.value === 'All' ? undefined : options.selectedPodName.value,
      container:
        options.selectedContainerName.value === 'All'
          ? undefined
          : options.selectedContainerName.value,
      tailLines: options.tailLines.value,
      ...(hasFilter
        ? {
            searchQuery: searchQuery.value,
            isRegex: isRegex.value,
            isExclude: isExclude.value
          }
        : {})
    })
  }

  const refreshLogs = async () => {
    if (isRefreshing.value) return
    isRefreshing.value = true
    isPaused.value = false
    isFollowing.value = true
    try {
      await startStreaming()
    } catch (error) {
      console.error('Failed to refresh logs:', error)
    } finally {
      if (refreshTimeout) {
        clearTimeout(refreshTimeout)
      }
      refreshTimeout = setTimeout(() => {
        isRefreshing.value = false
        refreshTimeout = null
      }, 400)
    }
  }

  const parseLogLine = (rawLine: string) => {
    let text = rawLine
    let timestamp: string | undefined

    const tsRegex =
      /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d+Z|\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z)\s?/
    const match = rawLine.match(tsRegex)
    if (match) {
      const rawTimestamp = match[1]
      if (rawTimestamp) {
        try {
          const date = new Date(rawTimestamp)
          timestamp = isNaN(date.getTime()) ? rawTimestamp : date.toLocaleString()
        } catch {
          timestamp = rawTimestamp
        }
      }
      text = rawLine.replace(tsRegex, '')
    }

    return { text, timestamp }
  }

  const getScrollElement = (): HTMLElement | null => {
    if (!virtualScrollerRef.value) return null
    const vs = virtualScrollerRef.value as unknown as {
      $el?: HTMLElement
      element?: HTMLElement
    }
    return vs.element || vs.$el || null
  }

  const performScrollToBottom = () => {
    const el = getScrollElement()
    if (el) {
      el.scrollTop = el.scrollHeight
    } else if (virtualScrollerRef.value && filteredLogLines.value.length > 0) {
      virtualScrollerRef.value.scrollToIndex(filteredLogLines.value.length - 1)
    }
  }

  const isAtBottom = ref<boolean>(true)
  let isProgrammaticScrolling = false
  let isScrollScheduled = false
  let scrollRafId: number | null = null

  const scheduleFollowScroll = () => {
    if (isScrollScheduled || !isFollowing.value) return
    isScrollScheduled = true
    isProgrammaticScrolling = true

    void nextTick(() => {
      const runScroll = () => {
        isScrollScheduled = false
        scrollRafId = null
        if (isFollowing.value) {
          performScrollToBottom()
        }

        if (typeof requestAnimationFrame === 'function') {
          requestAnimationFrame(() => {
            isProgrammaticScrolling = false
          })
        } else {
          setTimeout(() => {
            isProgrammaticScrolling = false
          }, 20)
        }
      }

      if (typeof requestAnimationFrame === 'function') {
        scrollRafId = requestAnimationFrame(runScroll)
      } else {
        runScroll()
      }
    })
  }

  const scrollToBottom = () => {
    isAtBottom.value = true
    isFollowing.value = true
    isProgrammaticScrolling = true

    performScrollToBottom()

    void nextTick(() => {
      performScrollToBottom()
      if (typeof requestAnimationFrame === 'function') {
        scrollRafId = requestAnimationFrame(() => {
          performScrollToBottom()
          isProgrammaticScrolling = false
          scrollRafId = null
        })
      } else {
        isProgrammaticScrolling = false
      }
    })
  }

  const onScroll = (event: Event) => {
    const target = event.target as HTMLElement
    if (!target) return
    const tolerance = 20
    const atBottom = target.scrollHeight - target.scrollTop - target.clientHeight <= tolerance

    if (isProgrammaticScrolling) {
      if (atBottom) {
        isAtBottom.value = true
      }
      return
    }

    isAtBottom.value = atBottom

    if (!atBottom && isFollowing.value) {
      isFollowing.value = false
    }
  }

  const syncInternalBuffer = () => {
    if (internalBuffer.length === 0 && logLines.value.length > 0) {
      internalBuffer = [...logLines.value]
    }
  }

  const flushBuffer = () => {
    const isAll = options.tailLines.value === TAIL_ALL_LINES
    const cap = isAll ? maxLogLinesAll : maxLogLines
    if (internalBuffer.length > cap + 100) {
      internalBuffer = internalBuffer.slice(-cap)
    }
    logLines.value = internalBuffer.slice()
  }

  const handleLogLine = (data: { pod: string; container: string; line: string }) => {
    if (isPaused.value) return
    syncInternalBuffer()

    const { text, timestamp } = parseLogLine(data.line)
    internalBuffer.push({
      pod: data.pod,
      container: data.container,
      text,
      timestamp
    })

    flushBuffer()

    if (isFollowing.value) {
      scheduleFollowScroll()
    }
  }

  const handleLogLinesChunk = (data: { pod: string; container: string; lines: string[] }) => {
    if (isPaused.value || !data.lines || data.lines.length === 0) return
    syncInternalBuffer()

    for (const rawLine of data.lines) {
      const { text, timestamp } = parseLogLine(rawLine)
      internalBuffer.push({
        pod: data.pod,
        container: data.container,
        text,
        timestamp
      })
    }

    flushBuffer()

    if (isFollowing.value) {
      scheduleFollowScroll()
    }
  }

  const filteredLogLines = computed(() =>
    filterAndPaginateLogLines(logLines.value, {
      query: searchQuery.value,
      isRegex: isRegex.value,
      isExclude: isExclude.value,
      tailLines: options.tailLines.value
    })
  )

  const clearLogs = () => {
    internalBuffer = []
    logLines.value = []
  }

  const isCopied = ref<boolean>(false)

  const copyLogs = async () => {
    const content = filteredLogLines.value
      .map((l) => `${l.timestamp ? l.timestamp + ' ' : ''}[${l.pod}/${l.container}] ${l.text}`)
      .join('\n')

    try {
      await navigator.clipboard.writeText(content)
      isCopied.value = true
      setTimeout(() => {
        isCopied.value = false
      }, 1500)
    } catch (err) {
      console.error('Failed to copy logs to clipboard:', err)
    }
  }

  const downloadLogs = async (): Promise<DownloadLogsResult> => {
    if (filteredLogLines.value.length === 0) {
      return { status: 'cancelled' }
    }

    const content = filteredLogLines.value
      .map((l) => `${l.timestamp ? l.timestamp + ' ' : ''}[${l.pod}/${l.container}] ${l.text}`)
      .join('\n')

    const defaultFilename = `${options.selectedWorkloadName.value || 'workload'}-logs.txt`

    const savePath = await os.showSaveDialog({
      title: 'Save Logs As',
      defaultPath: defaultFilename,
      filters: [
        { name: 'Text Files', extensions: ['txt', 'log'] },
        { name: 'All Files', extensions: ['*'] }
      ]
    })

    if (!savePath) {
      // In non-Tauri browser environments, showSaveDialog returns null because native dialog is unavailable.
      // Fallback to browser download if running in a real browser window without Tauri.
      const isBrowserOnly =
        typeof window !== 'undefined' &&
        typeof document !== 'undefined' &&
        !('__TAURI_INTERNALS__' in window || '__TAURI__' in window)

      if (isBrowserOnly) {
        try {
          await filesystem.writeTextFile(defaultFilename, content)
          return { status: 'saved', filePath: defaultFilename }
        } catch (err) {
          return { status: 'error', error: String(err) }
        }
      }

      return { status: 'cancelled' }
    }

    try {
      await filesystem.writeTextFile(savePath, content)
      return { status: 'saved', filePath: savePath }
    } catch (err) {
      console.error('Failed to save logs to file:', err)
      return { status: 'error', error: String(err) }
    }
  }

  if (getCurrentInstance()) {
    onMounted(async () => {
      if (options.onMountedCallback) {
        await options.onMountedCallback()
      }
      // LogLineReceived is kept for backward compatibility; stream_pod_logs now
      // always emits LogLinesChunkReceived (even for single lines).
      events.on(OrbitEvents.LogLineReceived, handleLogLine)
      events.on(OrbitEvents.LogLinesChunkReceived, handleLogLinesChunk)
      startStreaming()
    })

    onUnmounted(async () => {
      if (refreshTimeout) {
        clearTimeout(refreshTimeout)
        refreshTimeout = null
      }
      if (filterDebounceTimer) {
        clearTimeout(filterDebounceTimer)
        filterDebounceTimer = null
      }
      if (scrollRafId !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(scrollRafId)
        scrollRafId = null
      }
      isScrollScheduled = false
      events.off(OrbitEvents.LogLineReceived, handleLogLine)
      events.off(OrbitEvents.LogLinesChunkReceived, handleLogLinesChunk)
      await kubernetesService.stopLogs()
    })
  }

  watch(
    [
      options.selectedNamespace,
      options.selectedWorkloadName,
      options.selectedWorkloadKind,
      options.selectedPodName,
      options.selectedContainerName,
      options.tailLines
    ],
    () => {
      startStreaming()
    }
  )

  watch([searchQuery, isRegex, isExclude], () => {
    if (filterDebounceTimer) {
      clearTimeout(filterDebounceTimer)
    }
    filterDebounceTimer = setTimeout(() => {
      filterDebounceTimer = null
      if (isPaused.value) return
      void startStreaming()
    }, 350)
  })

  return {
    logLines,
    maxLogLines,
    virtualScrollerRef,
    searchQuery,
    isRegex,
    isExclude,
    showTimestamps,
    isPaused,
    isFullscreen,
    isFollowing,
    filteredLogLines,
    isAtBottom,
    onScroll,
    scrollToBottom,
    clearLogs,
    downloadLogs,
    copyLogs,
    isCopied,
    isRefreshing,
    refreshLogs,
    handleLogLine,
    handleLogLinesChunk
  }
}
