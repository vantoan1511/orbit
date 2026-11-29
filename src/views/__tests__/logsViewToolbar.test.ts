import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const logsViewPath = resolve(import.meta.dirname, '../LogsView.vue')
const logsViewSource = readFileSync(logsViewPath, 'utf-8')

test('LogsView.vue contains Exclude checkbox bound to isExclude and disables HighlightedText query in exclude mode', () => {
  assert.ok(
    logsViewSource.includes('isExclude'),
    'LogsView.vue should destructure and bind isExclude'
  )
  assert.ok(
    logsViewSource.includes('inputId="is-exclude"'),
    'LogsView.vue should render Checkbox with inputId="is-exclude"'
  )
  assert.ok(
    logsViewSource.includes(':query="isExclude ? \'\' : searchQuery"'),
    'HighlightedText should receive empty query when isExclude is true'
  )
})

test('LogsView.vue right-side toolbar has Refresh, Pause/Resume, Copy & Download dropdown, and More icon-only menu', () => {
  assert.ok(
    logsViewSource.includes("import Menu from 'primevue/menu'"),
    'LogsView.vue should import PrimeVue Menu'
  )
  assert.ok(logsViewSource.includes('pi-refresh'), 'Toolbar should include Refresh button')
  assert.ok(
    logsViewSource.includes("isPaused ? 'pi pi-play' : 'pi pi-pause'"),
    'Toolbar should include Pause/Resume button'
  )
  assert.ok(
    logsViewSource.includes('Copy Logs') && logsViewSource.includes('Download Logs'),
    'Copy & Download menu should include Copy Logs and Download Logs items'
  )
  assert.ok(
    logsViewSource.includes('pi-ellipsis-v') &&
      logsViewSource.includes('v-tooltip.bottom="\'More\'"'),
    'Toolbar should include icon-only More button with pi-ellipsis-v'
  )
  assert.ok(
    logsViewSource.includes('Clear Logs') &&
      logsViewSource.includes('Highlight Rules') &&
      logsViewSource.includes('Fullscreen'),
    'More menu should include Clear Logs, Highlight Rules, and Fullscreen items'
  )
})
