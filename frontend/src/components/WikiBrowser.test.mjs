import { readFileSync } from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import test from 'node:test'

// 在没有浏览器的情况下执行组件里真实的 `[[slug|名称]]` 改写逻辑。
function subject() {
  const source = readFileSync(new URL('./WikiBrowser.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1]
    .replace(/^import .*$/gm, '')
  const sandbox = {
    console,
    encodeURIComponent,
    ref: (value) => ({ value }),
    computed: (get) => ({ get value() { return get() } }),
    defineProps: (spec) => Object.fromEntries(Object.entries(spec).map(([key, value]) => [key, value.default])),
    defineEmits: () => () => {},
    watch() {},
    onMounted() {},
    onBeforeUnmount() {},
  }
  vm.runInNewContext(`${source}\nglobalThis.subject = { rewriteWikiLinks, extractHeadings };`, sandbox)
  return sandbox.subject
}

const { rewriteWikiLinks, extractHeadings } = subject()

test('rewrites labelled wiki links into internal anchors', () => {
  assert.equal(
    rewriteWikiLinks('参见 [[entity/张三|张三]] 与 [[concept/rag|RAG]]。'),
    `参见 [张三](#wiki/${encodeURIComponent('entity/张三')}) 与 [RAG](#wiki/concept%2Frag)。`,
  )
})

test('falls back to the slug when no label is given', () => {
  assert.equal(rewriteWikiLinks('见 [[entity/张三]]'), `见 [entity/张三](#wiki/${encodeURIComponent('entity/张三')})`)
})

test('leaves fenced code blocks alone', () => {
  const source = ['正文 [[concept/rag|RAG]]', '```text', '代码里的 [[concept/rag|RAG]]', '```', '结尾 [[concept/rag|RAG]]'].join('\n')
  const lines = rewriteWikiLinks(source).split('\n')
  assert.match(lines[0], /#wiki\/concept%2Frag/)
  assert.equal(lines[2], '代码里的 [[concept/rag|RAG]]')
  assert.match(lines[4], /#wiki\/concept%2Frag/)
})

test('leaves tilde fences alone too', () => {
  const lines = rewriteWikiLinks('~~~\n[[concept/rag|RAG]]\n~~~').split('\n')
  assert.equal(lines[1], '[[concept/rag|RAG]]')
})

test('drops empty link targets instead of emitting broken anchors', () => {
  assert.equal(rewriteWikiLinks('空的 [[ | 名字]]'), '空的 名字')
})

test('extractHeadings collects h1-h3 outside fenced code blocks and cleans wiki link markup', () => {
  const md = [
    '# 概述',
    '## [[concept/rag|检索增强]] 架构',
    '```md',
    '# 代码块内的假标题',
    '```',
    '### 实现细节',
    '#### 四级标题不收录',
  ].join('\n')
  assert.deepEqual(
    JSON.parse(JSON.stringify(extractHeadings(md))),
    [
      { index: 0, level: 1, text: '概述' },
      { index: 1, level: 2, text: '检索增强 架构' },
      { index: 2, level: 3, text: '实现细节' },
    ],
  )
})

async function pagesOpenedOnMount({ initialSlug = '', groups = [], updatedAt = 0 } = {}) {
  const source = readFileSync(new URL('./WikiBrowser.vue', import.meta.url), 'utf8')
    .match(/<script setup>([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
  const opened = []
  let mounted
  const sandbox = {
    ref: (value) => ({ value }),
    computed: (get) => ({ get value() { return get() } }),
    defineProps: () => ({ kbId: 7, initialSlug }),
    defineEmits: () => () => {},
    watch() {}, onBeforeUnmount() {}, onMounted: (handler) => { mounted = handler },
    document: { querySelector: () => null },
    api: {
      getWikiIndex: async () => ({ groups, updated_at: updatedAt }),
      getWikiStatus: async () => ({}),
      getWikiConfig: async () => ({}),
      getWikiPage: async (kbId, slug) => {
        opened.push([kbId, slug])
        return { page: { slug } }
      },
    },
  }
  vm.runInNewContext(source, sandbox)
  await mounted()
  return opened
}

test('search deep link opens the requested page without falling back to the index', async () => {
  const opened = await pagesOpenedOnMount({ initialSlug: 'concept/orbit', updatedAt: 10 })
  assert.deepEqual(opened, [[7, 'concept/orbit']])
})

test('an empty Wiki displays the empty state without fetching a missing index', async () => {
  assert.deepEqual(await pagesOpenedOnMount(), [])
})

test('manual entries open directly until a Wiki index exists', async () => {
  const groups = [{ page_type: 'concept', items: [{ slug: 'concept/orbit' }] }]
  assert.deepEqual(await pagesOpenedOnMount({ groups }), [[7, 'concept/orbit']])
  assert.deepEqual(await pagesOpenedOnMount({ groups, updatedAt: 10 }), [[7, 'index']])
})
