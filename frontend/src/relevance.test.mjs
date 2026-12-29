import assert from 'node:assert/strict'
import test from 'node:test'
import { formatScore, resultScore } from './relevance.js'

test('chat references and search results distinguish real zero, missing, and raw reranker scores', () => {
  for (const [score, expected] of [
    [0, '0%'], [0.004, '<1%'], [0.876, '88%'], [1, '100%'],
    [3.141, '3.14 分'], [-1.5, '-1.50 分'], ['0.75', '75%'],
  ]) {
    assert.equal(formatScore({ score }), expected)
  }
  for (const score of [null, undefined, NaN, Infinity, -Infinity, ' ', 'no score', false, []]) {
    assert.equal(resultScore({ score }), null)
    assert.equal(formatScore({ score }), '')
  }
  assert.equal(formatScore({ score: 0, judge_score: 0.91 }), '0%')
  assert.equal(formatScore({ judge_score: 0.91 }), '91%')
  assert.equal(formatScore({ relevance: 0.82 }), '82%')
})
