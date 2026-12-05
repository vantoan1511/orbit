import assert from 'node:assert/strict'
import test from 'node:test'
import { storage } from '../../services/nativeService.ts'
import {
  GPUI_ANNOUNCEMENT_STORAGE_KEY,
  useGpuiAnnouncementBanner
} from '../useGpuiAnnouncementBanner.ts'

test('useGpuiAnnouncementBanner starts hidden before hydration to prevent startup flash', () => {
  const { isHydrated, isDismissed, isVisible } = useGpuiAnnouncementBanner()

  assert.equal(isHydrated.value, false)
  assert.equal(isDismissed.value, false)
  assert.equal(isVisible.value, false)
})

test('loadState keeps banner hidden when native storage resolves to true', async () => {
  const originalGetData = storage.getData
  let requestedKey = ''
  storage.getData = async (key: string) => {
    requestedKey = key
    return 'true'
  }

  try {
    const { isHydrated, isDismissed, isVisible, loadState } = useGpuiAnnouncementBanner()

    await loadState()

    assert.equal(requestedKey, GPUI_ANNOUNCEMENT_STORAGE_KEY)
    assert.equal(isHydrated.value, true)
    assert.equal(isDismissed.value, true)
    assert.equal(isVisible.value, false)
  } finally {
    storage.getData = originalGetData
  }
})

test('loadState shows banner when key is missing, null, or false', async () => {
  const originalGetData = storage.getData
  const originalWarn = console.warn
  const warnings: unknown[][] = []
  console.warn = (...args: unknown[]) => {
    warnings.push(args)
  }

  try {
    // Storage read failure fails open and logs warning
    storage.getData = async () => {
      throw new Error('Key not found')
    }
    const missingCase = useGpuiAnnouncementBanner()
    await missingCase.loadState()
    assert.equal(missingCase.isHydrated.value, true)
    assert.equal(missingCase.isDismissed.value, false)
    assert.equal(missingCase.isVisible.value, true)
    assert.equal(warnings.length, 1)

    // Null value (first launch)
    storage.getData = async () => null
    const nullCase = useGpuiAnnouncementBanner()
    await nullCase.loadState()
    assert.equal(nullCase.isHydrated.value, true)
    assert.equal(nullCase.isDismissed.value, false)
    assert.equal(nullCase.isVisible.value, true)

    // Explicit false value
    storage.getData = async () => 'false'
    const falseCase = useGpuiAnnouncementBanner()
    await falseCase.loadState()
    assert.equal(falseCase.isHydrated.value, true)
    assert.equal(falseCase.isDismissed.value, false)
    assert.equal(falseCase.isVisible.value, true)
  } finally {
    storage.getData = originalGetData
    console.warn = originalWarn
  }
})

test('loadState falls back cleanly when storage read times out', async () => {
  const originalGetData = storage.getData
  const originalWarn = console.warn
  const warnings: unknown[][] = []
  storage.getData = () => new Promise<string>(() => {})
  console.warn = (...args: unknown[]) => {
    warnings.push(args)
  }

  try {
    const { isHydrated, isDismissed, isVisible, loadState } = useGpuiAnnouncementBanner({
      timeoutMs: 25
    })

    await loadState()

    assert.equal(isHydrated.value, true)
    assert.equal(isDismissed.value, false)
    assert.equal(isVisible.value, true)
    assert.equal(warnings.length, 1)
  } finally {
    storage.getData = originalGetData
    console.warn = originalWarn
  }
})

test('dismiss hides banner optimistically and persists dismissal to native storage', async () => {
  const originalSetData = storage.setData
  let savedKey = ''
  let savedVal: string | null | undefined
  let resolveWrite!: () => void

  storage.setData = (key: string, val?: string | null) => {
    savedKey = key
    savedVal = val
    return new Promise<void>((resolve) => {
      resolveWrite = resolve
    })
  }

  try {
    const { isHydrated, isDismissed, isVisible, dismiss } = useGpuiAnnouncementBanner()
    isHydrated.value = true
    assert.equal(isVisible.value, true)

    const dismissPromise = dismiss()

    // Optimistic state update happens synchronously before storage write resolves
    assert.equal(isDismissed.value, true)
    assert.equal(isVisible.value, false)

    resolveWrite()
    await dismissPromise

    assert.equal(savedKey, GPUI_ANNOUNCEMENT_STORAGE_KEY)
    assert.equal(savedVal, 'true')
  } finally {
    storage.setData = originalSetData
  }
})

test('dismiss warns and keeps banner hidden when native storage write fails', async () => {
  const originalSetData = storage.setData
  const originalWarn = console.warn
  const warnings: unknown[][] = []

  storage.setData = async () => {
    throw new Error('Disk write failed')
  }
  console.warn = (...args: unknown[]) => {
    warnings.push(args)
  }

  try {
    const { isHydrated, isDismissed, isVisible, dismiss } = useGpuiAnnouncementBanner()
    isHydrated.value = true

    await dismiss()

    assert.equal(isDismissed.value, true)
    assert.equal(isVisible.value, false)
    assert.equal(warnings.length, 1)
  } finally {
    storage.setData = originalSetData
    console.warn = originalWarn
  }
})
