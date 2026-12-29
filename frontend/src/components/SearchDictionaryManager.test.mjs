import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import test from 'node:test'
import { computed, effectScope, nextTick, reactive, ref, watch } from 'vue'

function subject(initialStatus = 'idle') {
  const source = readFileSync(new URL('./SearchDictionaryManager.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1]
    .replace(/^import .*$/gm, '')

  const props = reactive({ active: true })
  const lexiconCalls = []
  const synonymCalls = []
  let statusCalls = 0
  let currentStatus = initialStatus
  const intervals = new Map()
  let nextTimerId = 1
  let mounted = null
  let unmounted = null

  const sandbox = {
    ref,
    computed,
    watch,
    onMounted: (fn) => { mounted = fn },
    onBeforeUnmount: (fn) => { unmounted = fn },
    defineProps: () => props,
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    document: { hidden: false },
    setInterval: (fn, ms) => {
      const id = nextTimerId++
      intervals.set(id, { fn, ms })
      return id
    },
    clearInterval: (id) => {
      intervals.delete(id)
    },
    setTimeout,
    confirmDialog: async () => true,
    api: {
      listLexicons: async (params) => {
        lexiconCalls.push(params)
        return { items: [], total: 45 }
      },
      listSynonyms: async (params) => {
        synonymCalls.push(params)
        return { items: [], total: 35 }
      },
      getIndexRebuildStatus: async () => {
        statusCalls++
        return { status: currentStatus, total_docs: 10, processed_docs: 5, progress_pct: 50 }
      },
    },
  }

  const scope = effectScope()
  const exposed = scope.run(() =>
    vm.runInNewContext(
      `${source}\n;({ lexiconPage, lexiconPageSize, synonymPage, synonymPageSize, refreshLexicons, refreshSynonyms, refreshStatus, rebuildStatus })`,
      sandbox,
    ),
  )

  return {
    props,
    exposed,
    lexiconCalls,
    synonymCalls,
    intervals,
    getStatusCalls: () => statusCalls,
    setStatus: (status) => { currentStatus = status },
    mount: () => mounted?.(),
    unmount: () => {
      unmounted?.()
      scope.stop()
    },
  }
}

test('polls rebuild status only while active and rebuilding', async () => {
  const s = subject('idle')
  await s.mount()
  assert.equal(s.intervals.size, 0)

  s.setStatus('running')
  await s.exposed.refreshStatus()
  await nextTick()
  assert.equal(s.intervals.size, 1)

  // Switching away from the dictionary tab stops polling immediately.
  s.props.active = false
  await nextTick()
  assert.equal(s.intervals.size, 0)

  // Returning to the tab while still running resumes polling.
  s.props.active = true
  await nextTick()
  assert.equal(s.intervals.size, 1)

  // Finishing rebuild stops polling.
  s.setStatus('completed')
  await s.exposed.refreshStatus()
  await nextTick()
  assert.equal(s.intervals.size, 0)

  s.unmount()
})

test('paginates lexicons and synonyms using limit and offset', async () => {
  const s = subject('idle')
  await s.mount()
  assert.deepEqual(
    { limit: s.lexiconCalls[0].limit, offset: s.lexiconCalls[0].offset },
    { limit: 20, offset: 0 },
  )

  s.exposed.lexiconPage.value = 2
  await s.exposed.refreshLexicons()
  assert.deepEqual(
    { limit: s.lexiconCalls[1].limit, offset: s.lexiconCalls[1].offset },
    { limit: 20, offset: 20 },
  )

  // Filtering resets back to page 1.
  await s.exposed.refreshLexicons({ resetPage: true })
  assert.equal(s.exposed.lexiconPage.value, 1)
  assert.equal(s.lexiconCalls[2].offset, 0)

  s.exposed.synonymPage.value = 2
  await s.exposed.refreshSynonyms()
  assert.equal(s.synonymCalls[1].offset, 20)

  s.unmount()
})
