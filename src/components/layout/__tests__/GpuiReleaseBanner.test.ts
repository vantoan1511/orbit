import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import test from 'node:test'

test('GpuiReleaseBanner follows Orbit design tokens, PrimeVue controls, and storage boundaries', () => {
  const filePath = path.resolve(process.cwd(), 'src/components/layout/GpuiReleaseBanner.vue')
  assert.ok(fs.existsSync(filePath), 'GpuiReleaseBanner.vue must exist')

  const content = fs.readFileSync(filePath, 'utf-8')

  assert.ok(
    content.includes('data-component="gpui-release-banner"'),
    'GpuiReleaseBanner must declare data-component="gpui-release-banner"'
  )
  assert.ok(
    content.includes('useGpuiAnnouncementBanner'),
    'GpuiReleaseBanner must use useGpuiAnnouncementBanner composable'
  )
  assert.ok(!content.includes('loadState'), 'GpuiReleaseBanner must not call loadState')
  assert.ok(
    !content.includes('onMounted'),
    'GpuiReleaseBanner must not use onMounted for storage hydration'
  )
  assert.ok(
    content.includes('<Button') && content.includes('v-tooltip'),
    'GpuiReleaseBanner must render a PrimeVue <Button> with v-tooltip'
  )
  assert.ok(!content.includes('<button'), 'GpuiReleaseBanner must not use raw HTML <button> tags')
  assert.ok(
    !/(?:^|[\s:])title=/.test(content),
    'GpuiReleaseBanner must not use native title= attributes'
  )
  assert.ok(
    content.includes('bg-(--info-soft)') &&
      content.includes('border-(--border)') &&
      content.includes('text-(--info)'),
    'GpuiReleaseBanner must use Orbit semantic design tokens'
  )
  assert.ok(
    !content.includes('localStorage') && !content.includes('sessionStorage'),
    'GpuiReleaseBanner must never access browser localStorage or sessionStorage'
  )
  assert.ok(
    !content.includes('@tauri-apps/api'),
    'GpuiReleaseBanner must not import @tauri-apps/api directly'
  )
})

test('AppLayout mounts GpuiReleaseBanner inside workspace shell above AppTabBar', () => {
  const filePath = path.resolve(process.cwd(), 'src/components/layout/AppLayout.vue')
  const content = fs.readFileSync(filePath, 'utf-8')

  assert.ok(
    content.includes("import GpuiReleaseBanner from './GpuiReleaseBanner.vue'"),
    'AppLayout must import GpuiReleaseBanner'
  )

  const bannerIdx = content.indexOf('<GpuiReleaseBanner')
  const tabBarIdx = content.indexOf('<AppTabBar')

  assert.ok(bannerIdx !== -1, 'AppLayout must render <GpuiReleaseBanner />')
  assert.ok(tabBarIdx !== -1, 'AppLayout must render <AppTabBar />')
  assert.ok(
    bannerIdx < tabBarIdx,
    'AppLayout must place <GpuiReleaseBanner /> directly above <AppTabBar />'
  )
})
