import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import test from 'node:test'
import { computed, effectScope, nextTick, reactive, ref, watch } from 'vue'

function subject(initialStatus = 'idle', api = {}) {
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
    toast: { success() {} },
    confirmDialog: async () => true,
    api: {
      ...api,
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
      `${source}\n;({ lexiconPage, lexiconPageSize, synonymPage, synonymPageSize, refreshLexicons, refreshSynonyms, refreshStatus, rebuildStatus,
        activeSection, lexicons, selected, openEditor, editForm, editDialog, submitEdit, pendingChanges, error, busy,
        batchSetEnabled, batchProgress })`,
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

test('the shared editor preserves optional lexicon fields and marks successful writes for publication', async () => {
  const writes = []
  const s = subject('idle', {
    createLexicon: async payload => writes.push({ ...payload }),
    updateLexicon: async (id, payload) => writes.push({ id, ...payload }),
  })
  const { openEditor, editForm, editDialog, submitEdit, pendingChanges } = s.exposed
  openEditor()
  editForm.value.term = '  图谱  '
  await submitEdit()
  assert.equal(editDialog.value, null)
  assert.deepEqual(writes[0], { term: '图谱', enabled: true })
  openEditor({ id: 12, term: '图谱', freq: 3, tag: 'n', enabled: false })
  editForm.value.tag = ''
  await submitEdit()
  assert.deepEqual(writes[1], { id: 12, term: '图谱', freq: 3, tag: '', enabled: false })
  assert.equal(pendingChanges.value, 2)
  assert.equal(s.lexiconCalls.length, 2)
  s.unmount()
})

test('switching dictionary tabs keeps selections separate and sends synonym fields only', async () => {
  const writes = []
  const s = subject('idle', {
    createSynonym: async data => writes.push({ ...data }),
    updateSynonym: async (id, data) => writes.push({ id, ...data }),
  })
  const { activeSection, selected, openEditor, editForm, submitEdit, pendingChanges } = s.exposed
  selected.value = [3]
  activeSection.value = 'synonym'
  assert.equal(selected.value.length, 0)
  openEditor()
  Object.assign(editForm.value, { term: ' 知识库 ', synonym: ' KB ', weight: '0.8' })
  await submitEdit()
  assert.deepEqual(writes[0], { term: '知识库', synonym: 'KB', weight: 0.8, bidirectional: true, enabled: true })
  openEditor({ id: 4, ...writes[0], bidirectional: false })
  editForm.value.enabled = false
  await submitEdit()
  assert.deepEqual(writes[1], { ...writes[0], id: 4, bidirectional: false, enabled: false })
  assert.equal(s.synonymCalls.length, 2)
  assert.equal(pendingChanges.value, 0)
  activeSection.value = 'lexicon'
  assert.deepEqual([...selected.value], [3])
  s.unmount()
})

test('validation and failed writes keep the editor open with the original draft', async () => {
  const s = subject('idle', {
    createLexicon: async () => { throw new Error('重复词条') },
  })
  const { openEditor, editForm, editDialog, submitEdit, busy, error, pendingChanges } = s.exposed
  openEditor()
  Object.assign(editForm.value, { term: '知识库', freq: 0 })
  await submitEdit()
  assert.match(error.value, /词频/)
  editForm.value.freq = 1
  await submitEdit()
  assert.equal(error.value, '重复词条')
  assert.equal(editForm.value.term, '知识库')
  assert.equal(editDialog.value.type, 'lexicon')
  assert.equal(busy.value, false)
  assert.equal(pendingChanges.value, 0)
  s.unmount()
})

test('batch updates count successful changes only and leave failures visible', async () => {
  const s = subject('idle', {
    toggleLexiconEnabled: async (id) => {
      if (id === 2) throw new Error('失败')
    },
  })
  const { lexicons, selected, batchSetEnabled, batchProgress, pendingChanges, error } = s.exposed
  lexicons.value = [{ id: 1, enabled: false }, { id: 2, enabled: false }, { id: 3, enabled: true }]
  selected.value = [1, 2, 3]
  await batchSetEnabled('lexicon', true)
  assert.equal(pendingChanges.value, 1)
  assert.match(error.value, /1 条失败/)
  assert.equal(batchProgress.value, null)
  assert.equal(selected.value.length, 0)
  s.unmount()
})
