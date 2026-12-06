import assert from 'node:assert/strict'
import test from 'node:test'
import { storage } from '../../services/nativeService.ts'
import { useGpuiAnnouncementBanner } from '../useGpuiAnnouncementBanner.ts'

test('useGpuiAnnouncementBanner starts visible on startup with isDismissed false', () => {
  const { isDismissed, isVisible } = useGpuiAnnouncementBanner()

  assert.equal(isDismissed.value, false)
  assert.equal(isVisible.value, true)
})

test('dismiss hides the banner for the current session without touching native storage', () => {
  const originalGetData = storage.getData
  const originalSetData = storage.setData

  storage.getData = async () => {
    throw new Error('storage.getData should not be called')
  }
  storage.setData = async () => {
    throw new Error('storage.setData should not be called')
  }

  try {
    const { isDismissed, isVisible, dismiss } = useGpuiAnnouncementBanner()
    assert.equal(isVisible.value, true)

    dismiss()

    assert.equal(isDismissed.value, true)
    assert.equal(isVisible.value, false)
  } finally {
    storage.getData = originalGetData
    storage.setData = originalSetData
  }
})

test('new composable instance on next startup starts visible again', () => {
  const firstSession = useGpuiAnnouncementBanner()
  firstSession.dismiss()
  assert.equal(firstSession.isVisible.value, false)

  const nextSession = useGpuiAnnouncementBanner()
  assert.equal(nextSession.isDismissed.value, false)
  assert.equal(nextSession.isVisible.value, true)
})
