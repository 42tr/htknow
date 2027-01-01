import test from 'node:test'
import assert from 'node:assert/strict'
import { api } from './api.js'

test('deleting files and knowledge bases reports the server conflict and accepts an empty success', async (t) => {
  const error = '其他文件仍在复用待删除文件的解析结果，未删除任何内容。'
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({ code: 409, error }, { status: 409 }))
  await assert.rejects(api.deleteKnowledgeBase(1), { message: error })
  await assert.rejects(api.deleteFile(2), { message: error })
  await assert.rejects(api.batchDeleteFiles([2]), { message: error })
  fetch.mock.mockImplementation(async () => new Response(null, { status: 200 }))
  await api.deleteKnowledgeBase(1)
  await api.deleteFile(2)
})

test('slice writes preserve original content and report server conflicts', async (t) => {
  const slices = [{ id: 8, content: '修改', expected_content: '原文' }]
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({ error: '内容已更新' }, { status: 409 }))
  await assert.rejects(api.updateSlices(5, slices), /内容已更新/)
  const [url, options] = fetch.mock.calls[0].arguments
  assert.equal(url, '/api/v1/knowledge/files/5/slices')
  assert.equal(options.method, 'PUT')
  assert.equal(options.headers['Content-Type'], 'application/json')
  assert.deepEqual(JSON.parse(options.body), { slices })
})

test('graph requests retain scope, abort signals and the original fixed error', async (t) => {
  const { signal } = new AbortController()
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({ error: 'other' }, { status: 403 }))
  await assert.rejects(api.searchEntities('a & b', 'person', 1, 50, 3, signal), /搜索实体失败/)
  const [url, options] = fetch.mock.calls[0].arguments
  assert.equal(url, '/api/v1/knowledge/graph/entities?limit=50&q=a%20%26%20b&entity_type=person&kb_id=1&file_id=3')
  assert.equal(options.signal, signal)
})

test('wiki requests use configured identity and serialize filters', async (t) => {
  const values = { 'htknow.userId': 'alice', 'htknow.role': 'user', 'htknow.userName': '用户' }
  globalThis.window = { localStorage: { getItem: key => values[key] } }
  t.after(() => { delete globalThis.window })
  const { api } = await import('./api.js?user=alice')
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({ items: [] }))
  const { signal } = new AbortController()
  assert.deepEqual(await api.listWikiPages(2, { q: 'a b', offset: 0 }, signal), { items: [] })
  const [url, options] = fetch.mock.calls[0].arguments
  assert.equal(url, '/api/v1/knowledge/wiki/pages?kb_id=2&q=a+b&offset=0')
  assert.equal(options.signal, signal)
  assert.equal(options.headers['x-user-id'], 'alice')
  assert.equal(options.headers['x-role'], 'user')
  assert.equal(options.headers['x-user-name'], 'b64:' + Buffer.from('用户').toString('base64'))
})
