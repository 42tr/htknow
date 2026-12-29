<script setup>
import { ref, nextTick, onBeforeUnmount } from 'vue'
import { Marked } from 'marked'
import DOMPurify from 'dompurify'
import { api } from '../api'
import { vDialog } from '../dialog'
import { conversationHistory, citationExtension } from '../chatStream.js'
import { formatScore } from '../relevance.js'
import FileDetail from './FileDetail.vue'
import WikiBrowser from './WikiBrowser.vue'

const emit = defineEmits(['busy'])
const turns = ref([])
const busy = ref(false)
const stage = ref('')
const copiedIndex = ref(-1)
const scrollBox = ref(null)
const followAnswer = () => {
  if (typeof window !== 'undefined' && typeof document !== 'undefined') {
    const remaining = document.documentElement.scrollHeight - window.scrollY - window.innerHeight
    if (remaining <= 160) {
      nextTick(() => {
        window.scrollTo({ top: document.documentElement.scrollHeight })
      })
    }
    return
  }
  const box = scrollBox.value
  if (!box || box.scrollHeight - box.scrollTop - box.clientHeight > 100) return
  nextTick(() => { if (box.offsetParent) box.scrollTop = box.scrollHeight })
}
const selectedWiki = ref(null)
const selectedFile = ref(null)
const selectedSlice = ref(null)
const sourceError = ref('')
const notice = ref('')
let controller = null
let generation = 0
let sourceRequest = 0
const setBusy = (value) => { busy.value = value; emit('busy', value) }
const stop = () => controller?.abort()
const clear = () => {
  generation++
  controller?.abort()
  controller = null
  setBusy(false)
  turns.value = []
  selectedWiki.value = null
  selectedFile.value = null
  selectedSlice.value = null
  sourceError.value = ''
  stage.value = ''
  copiedIndex.value = -1
  sourceRequest++
  notice.value = ''
}
const render = (turn) => {
  const markdown = new Marked({ breaks: true, extensions: [citationExtension(turn.sources.map((s) => s.id))] })
  // 禁用用户/模型提供的原始 HTML，只有渲染器生成的引用按钮可以带 data-citation。
  markdown.use({ renderer: { html: () => '' } })
  return DOMPurify.sanitize(markdown.parse(turn.answer), { ADD_ATTR: ['data-citation'], FORBID_TAGS: ['img'] })
}
const copyAnswer = async (turn, index) => {
  if (!turn?.answer) return
  try {
    await navigator.clipboard?.writeText(turn.answer)
    copiedIndex.value = index
    setTimeout(() => {
      if (copiedIndex.value === index) copiedIndex.value = -1
    }, 2000)
  } catch {}
}
const ask = async ({ question, kbId }) => {
  if (busy.value || !question.trim()) return
  const scope = kbId ?? null
  if (turns.value.length && turns.value.at(-1).scope !== scope) {
    clear()
    notice.value = '已切换知识库，开始新的对话。'
  }
  const messages = conversationHistory(turns.value, scope)
  const turn = { question: question.trim(), answer: '', sources: [], scope, complete: false, error: '', stopped: false, truncated: false }
  turns.value.push(turn)
  nextTick(() => {
    if (typeof window !== 'undefined' && typeof document !== 'undefined') {
      window.scrollTo({ top: document.documentElement.scrollHeight, behavior: 'smooth' })
    } else if (scrollBox.value) {
      scrollBox.value.scrollTop = scrollBox.value.scrollHeight
    }
  })
  const index = turns.value.length - 1
  const run = ++generation
  controller = new AbortController()
  setBusy(true)
  stage.value = '正在思考…'
  try {
    await api.chat({ question: turn.question, kb_id: scope, messages }, {
      signal: controller.signal,
      onEvent(event, data) {
        if (run !== generation) return
        const current = turns.value[index]
        if (event === 'status') stage.value = ({ searching: '正在检索知识…', thinking: '正在思考…', generating: '正在生成回答…', verifying: '正在核验答案来源…', correcting: '正在修正回答…' })[data.stage] || '正在处理…'
        if (event === 'sources') current.sources = data.sources || []
        if (event === 'delta') { stage.value = '正在生成回答…'; followAnswer(); current.answer += data.text || '' }
        if (event === 'done') {
          current.truncated = data.finish_reason === 'length'
          current.complete = !current.truncated && ['stop', 'no_sources'].includes(data.finish_reason)
          if (!current.complete && !current.truncated) current.error = '模型未正常完成回答，请重试。'
        }
      },
    })
  } catch (error) {
    if (run !== generation) return
    if (error.name === 'AbortError') turns.value[index].stopped = true
    else turns.value[index].error = error.message || '对话失败，请重试'
  } finally {
    if (run === generation) { controller = null; setBusy(false) }
  }
}
const openSource = async (source) => {
  sourceError.value = ''
  selectedFile.value = null
  const request = ++sourceRequest
  if (source.result.wiki) { selectedWiki.value = source.result; return }
  selectedWiki.value = null
  try {
    const file = await api.getFile(source.result.file_id)
    if (request !== sourceRequest) return
    selectedFile.value = file
    selectedSlice.value = source.result.id
  } catch (error) { if (request === sourceRequest) sourceError.value = error.message }
}
const openWikiFile = async ({ id }) => {
  const request = ++sourceRequest
  sourceError.value = ''
  try {
    const file = await api.getFile(id)
    if (request !== sourceRequest) return
    selectedFile.value = file
    selectedSlice.value = null
  } catch (error) { if (request === sourceRequest) sourceError.value = error.message }
}
const handleAnswerClick = (event, turn) => {
  const citation = event.target.closest('button[data-citation]')
  if (citation) {
    const source = turn.sources.find((source) => String(source.id) === citation.dataset.citation)
    if (source) openSource(source)
  }
}
const retry = async (turn) => {
  if (busy.value || turns.value.at(-1) !== turn) return
  const question = turn.question
  const kbId = turn.scope
  turns.value.pop()
  await ask({ question, kbId })
}
onBeforeUnmount(() => { generation++; sourceRequest++; controller?.abort() })
defineExpose({ ask })
</script>

<template>
  <section class="chat-panel mx-auto max-w-4xl" aria-label="知识库对话">
    <div v-if="turns.length" class="flex justify-between items-center py-2">
      <span class="text-xs text-slate-400">对话仅保留在当前页面，刷新后清空</span>
      <button type="button" class="plain-button text-xs" @click="clear">新对话</button>
    </div>
    <p v-if="notice" class="text-sm text-slate-500 mb-2">{{ notice }}</p>
    <div ref="scrollBox" class="chat-messages">
      <article v-for="(turn, index) in turns" :key="index" class="chat-turn">
        <div class="chat-question">{{ turn.question }}</div>
        <div class="chat-answer-shell">
          <div class="answer-brand">
            <svg width="18" height="18" aria-hidden="true" viewBox="0 0 34 34" fill="currentColor">
              <path d="M2 3l13 5v23L2 26zM19 8l13-5v11l-13 5zM19 22l13-5v9l-13 5z"/>
            </svg>
            HTKnow
          </div>
          <div class="chat-answer" :aria-busy="busy && index === turns.length - 1" @click="handleAnswerClick($event, turn)" v-html="render(turn)"></div>
          <div v-if="busy && index === turns.length - 1" role="status" class="chat-stage-pill">
            <span class="chat-stage-dot" aria-hidden="true"></span>
            <span>{{ stage }}</span>
          </div>
          <p v-if="turn.error" role="alert" class="text-red-600 text-sm py-2">{{ turn.error }}</p>
          <p v-if="turn.stopped" class="text-slate-500 text-sm py-2">已停止生成，以上回答可能不完整。</p>
          <p v-if="turn.truncated" class="text-amber-700 text-sm py-2">回答达到长度上限，请缩小问题范围后重试。</p>
          <details v-if="turn.sources.length" class="chat-sources">
            <summary>参考资料 · {{ turn.sources.length }} 条（{{ turn.answer ? '点击回答中的编号查看原文' : '点击资料查看详情' }}）</summary>
            <div class="chat-sources-list">
              <button v-for="source in turn.sources" :key="source.id" type="button" class="chat-source" @click="openSource(source)">
                <div class="chat-source-head">
                  <span class="chat-source-index">[{{ source.id }}]</span>
                  <span class="chat-source-tag" :class="source.result.wiki ? 'is-wiki' : 'is-doc'">
                    {{ source.result.wiki ? 'Wiki' : '原文' }}
                  </span>
                  <span class="chat-source-title">{{ source.result.wiki?.page.title || source.result.file?.filename || '资料' }}</span>
                  <span v-if="formatScore(source.result)" class="chat-source-score" title="资料与本轮检索词的匹配程度，不代表答案正确率">
                    相关度 <strong>{{ formatScore(source.result) }}</strong>
                  </span>
                </div>
                <small>{{ source.result.content.slice(0, 180) }}</small>
              </button>
            </div>
          </details>
          <div v-if="!busy || index !== turns.length - 1" class="chat-turn-actions">
            <button
              v-if="turn.answer"
              type="button"
              class="plain-button text-xs"
              @click="copyAnswer(turn, index)"
            >
              {{ copiedIndex === index ? '已复制 ✓' : '复制回答' }}
            </button>
            <button
              v-if="!busy && index === turns.length - 1"
              type="button"
              class="plain-button text-xs"
              @click="retry(turn)"
            >
              重新生成
            </button>
          </div>
        </div>
      </article>
    </div>
    <div v-if="busy" class="flex justify-center mt-3">
      <button type="button" class="secondary-button button-sm" @click="stop">停止生成</button>
    </div>
    <p v-if="sourceError" role="alert" class="text-red-600 text-sm mt-2">{{ sourceError }}</p>
    <WikiBrowser v-if="selectedWiki" :kb-id="selectedWiki.wiki.page.kb_id" :initial-slug="selectedWiki.wiki.page.slug" @locate-file="openWikiFile" @close="selectedWiki = null" />
    <Teleport to="body">
      <div
        v-if="selectedFile"
        v-dialog
        role="dialog"
        aria-modal="true"
        aria-label="引用原文详情"
        class="detail-overlay"
        @click.self="selectedFile = null"
        @keydown.esc="selectedFile = null"
      >
        <FileDetail :file="selectedFile" :slice-id="selectedSlice" @close="selectedFile = null" />
      </div>
    </Teleport>
  </section>
</template>

<style scoped>
.answer-brand { display: flex; align-items: center; gap: 7px; font-weight: 600; color: var(--color-primary); margin-bottom: 12px; }
.chat-answer :deep(a) { color: var(--color-link); text-decoration: underline; }
.chat-answer :deep(blockquote) { border-left: 3px solid var(--color-primary); padding-left: 12px; color: var(--color-text-secondary); }

.chat-messages { display: flex; flex-direction: column; padding-bottom: 1rem; }
.chat-turn { padding: 1.25rem 0; border-bottom: 1px solid var(--color-border-light); }
.chat-turn:last-child { border-bottom: 0; }
.chat-question { margin: 0 0 1rem auto; padding: .75rem 1.05rem; border-radius: 1rem 1rem .25rem 1rem; background: var(--color-primary-light); color: var(--color-text-heading); max-width: 82%; width: fit-content; white-space: pre-wrap; overflow-wrap: anywhere; font-weight: 500; }
.chat-answer-shell { background: var(--color-surface); border: 1px solid var(--color-border); border-radius: 18px; padding: 20px; }
.chat-answer { line-height: 1.85; color: var(--color-text); overflow-wrap: anywhere; }
.chat-answer :deep(p) { margin: .6rem 0; }
.chat-answer :deep(p:first-child) { margin-top: 0; }
.chat-answer :deep(h1), .chat-answer :deep(h2), .chat-answer :deep(h3) { font-weight: 650; margin: 1rem 0 .5rem; color: var(--color-text-heading); }
.chat-answer :deep(ul), .chat-answer :deep(ol) { padding-left: 1.5rem; list-style: revert; }
.chat-answer :deep(pre) { overflow: auto; background: var(--color-bg-sidebar); padding: 1rem; border-radius: .5rem; }
.chat-answer :deep(table) { display: block; overflow-x: auto; border-collapse: collapse; }
.chat-answer :deep(td), .chat-answer :deep(th) { border: 1px solid var(--color-border); padding: .4rem .7rem; }
.chat-answer :deep(.chat-citation) { color: var(--color-primary); background: var(--color-primary-bg); padding: 0 .3rem; margin: 0 .08rem; border-radius: .3rem; cursor: pointer; font-size: .75rem; font-weight: 600; vertical-align: super; }
.chat-answer :deep(.chat-citation:hover) { background: var(--color-primary-light); }
.chat-stage-pill { display: inline-flex; align-items: center; gap: .5rem; margin-top: .5rem; padding: .35rem .75rem; border-radius: 999px; background: var(--color-primary-bg); color: var(--color-primary); font-size: .78rem; font-weight: 500; }
.chat-stage-dot { width: 7px; height: 7px; border-radius: 999px; background: var(--color-primary); animation: chatPulse 1.2s ease-in-out infinite; }
@keyframes chatPulse { 0%, 100% { opacity: 0.35; transform: scale(0.85); } 50% { opacity: 1; transform: scale(1.15); } }
.chat-sources { margin-top: .9rem; font-size: .8rem; color: var(--color-text-secondary); }
.chat-sources summary { cursor: pointer; user-select: none; }
.chat-sources-list { display: grid; grid-template-columns: minmax(0, 1fr); gap: .5rem; margin-top: .5rem; }
.chat-source { display: block; width: 100%; text-align: left; padding: .65rem .8rem; background: var(--color-surface-subtle); border: 1px solid var(--color-border); border-radius: .6rem; container-type: inline-size; }
.chat-source:hover { border-color: var(--color-primary); background: var(--color-primary-bg); }
.chat-source-head { display: flex; align-items: center; gap: .45rem; }
.chat-source-index { color: var(--color-primary); font-weight: 700; font-size: .78rem; flex: none; }
.chat-source-tag { padding: 1px 6px; border-radius: 999px; font-size: .7rem; font-weight: 600; flex: none; }
.chat-source-tag.is-wiki { background: var(--color-primary-light); color: var(--color-primary); }
.chat-source-tag.is-doc { background: var(--color-chip-bg); color: var(--color-text-secondary); }
.chat-source-title { min-width: 0; color: var(--color-text-heading); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.chat-source-score { flex: none; margin-left: auto; white-space: nowrap; font-size: .75rem; color: var(--color-text-secondary); font-variant-numeric: tabular-nums; }
.chat-source-score strong { color: var(--color-primary); font-weight: 600; }
.chat-source small { display: block; margin-top: .35rem; color: var(--color-text-muted); line-height: 1.5; overflow-wrap: anywhere; }
@container (max-width: 22rem) {
  .chat-source-head { flex-wrap: wrap; }
  .chat-source-title { order: 1; flex-basis: 100%; }
}
.chat-turn-actions { display: flex; align-items: center; gap: .25rem; margin-top: .65rem; padding-top: .5rem; border-top: 1px solid var(--color-border-light); }
</style>
